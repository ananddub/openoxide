mod common;
use common::*;
use host_runner::modules::{ModuleStore, sha256_hex};
use host_runner::sandbox::{RunRequest, TrapKind};
use std::time::{Duration, Instant};

fn req(op: &str) -> RunRequest {
    RunRequest {
        op: op.into(),
        ..Default::default()
    }
}

fn load(
    name: &str,
    wasm: &[u8],
    sandbox: std::sync::Arc<host_runner::sandbox::Sandbox>,
    dir: &std::path::Path,
) -> std::sync::Arc<host_runner::modules::LoadedModule> {
    let store = ModuleStore::open(dir.join("m"), sandbox).unwrap();
    store.install(name, "1", wasm, &sha256_hex(wasm)).unwrap()
}

#[test]
fn store_limits_enforce_ram_cap_and_host_recovers() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let m = load("oom", &oom_guest(), sb.clone(), tmp.path());

    let out = sb.run(
        &m.module,
        &RunRequest {
            mem_limit_bytes: 4 << 20,
            ..req("go")
        },
    );
    assert_eq!(out.trap, TrapKind::Oom, "{out:?}");
    assert!(!out.ok);

    let out = sb.run(
        &m.module,
        &RunRequest {
            mem_limit_bytes: 1,
            ..req("go")
        },
    );
    assert_eq!(out.trap, TrapKind::Oom, "initial memory must fit the cap: {out:?}");

    // A request for more than the host ceiling is clamped to it (64 MiB), not honoured.
    let t = Instant::now();
    let out = sb.run(
        &m.module,
        &RunRequest {
            mem_limit_bytes: 8 << 30,
            timeout_ms: 10_000,
            ..req("go")
        },
    );
    assert_eq!(out.trap, TrapKind::Oom, "{out:?}");
    assert!(t.elapsed() < Duration::from_secs(10));

    // The same sandbox keeps serving well-behaved guests afterwards.
    let ok = load("ok", &echo_guest("fine"), sb.clone(), tmp.path());
    let out = sb.run(&ok.module, &req("x"));
    assert!(out.ok && out.output == "fine", "{out:?}");
}

#[test]
fn fuel_metering_aborts_infinite_loop() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let m = load("spin", &spin_guest(), sb.clone(), tmp.path());
    let t = Instant::now();
    let out = sb.run(
        &m.module,
        &RunRequest {
            timeout_ms: 200,
            ..req("go")
        },
    );
    let took = t.elapsed();
    assert_eq!(out.trap, TrapKind::Timeout, "{out:?}");
    assert!(took < Duration::from_secs(1), "took {took:?}");
}

#[test]
fn exec_capability_allow_list() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let m = load("exec", &exec_guest(), sb.clone(), tmp.path());
    let run = |json: String| {
        sb.run(
            &m.module,
            &RunRequest {
                args_json: json,
                ..req("exec")
            },
        )
    };

    let ok = run(r#"{"program":"test","args":["-d","/tmp"]}"#.into());
    assert!(ok.ok && ok.output.contains(r#""exit":0"#), "{ok:?}");

    for denied in [
        r#"{"program":"sh","args":["-c","id"]}"#.to_string(),
        r#"{"program":"rm","args":["-rf","/"]}"#.to_string(),
        r#"{"program":"docker","args":["system","prune"]}"#.to_string(),
        r#"{"program":"git","args":["-c","core.sshCommand=x","fetch"]}"#.to_string(),
        r#"{"program":"tee","args":["/etc/passwd"]}"#.to_string(),
        format!(r#"{{"program":"tee","args":["{}/../escape"]}}"#, tmp.path().display()),
    ] {
        let out = run(denied.clone());
        assert!(!out.ok && out.output.is_empty(), "{denied} -> {out:?}");
    }

    // Archive commands are confined to the one form a Drop deployment uses, inside the writable roots.
    let root = tmp.path().display();
    for denied in [
        format!(r#"{{"program":"tar","args":["-xf","{root}/a.tar","-C","/etc"]}}"#),
        format!(r#"{{"program":"tar","args":["-xf","{root}/a.tar","-C","{root}","--to-command=id"]}}"#),
        format!(r#"{{"program":"tar","args":["-cf","{root}/a.tar","-C","{root}"]}}"#),
        format!(r#"{{"program":"unzip","args":["-o","-q","{root}/a.zip","-d","/etc"]}}"#),
        format!(r#"{{"program":"unzip","args":["-o","-q","/etc/a.zip","-d","{root}"]}}"#),
        format!(r#"{{"program":"rm","args":["-rf","{root}"]}}"#),
        format!(r#"{{"program":"rm","args":["-rf","{root}/../x"]}}"#),
        format!(r#"{{"program":"rm","args":["-rf","{root}/a","{root}/b"]}}"#),
    ] {
        let out = run(denied.clone());
        assert!(!out.ok && out.output.is_empty(), "{denied} -> {out:?}");
    }
    let build = tmp.path().join("build");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("f"), "x").unwrap();
    let ok = run(format!(r#"{{"program":"rm","args":["-rf","{}"]}}"#, build.display()));
    assert!(ok.ok && !build.exists(), "{ok:?}");

    let target = tmp.path().join("written.txt");
    let ok = run(format!(
        r#"{{"program":"tee","args":["{}"],"stdin":"hello"}}"#,
        target.display()
    ));
    assert!(ok.ok, "{ok:?}");
    assert_eq!(std::fs::read_to_string(target).unwrap(), "hello");
}

#[test]
fn old_arc_finishes_on_old_code_after_swap() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let store = ModuleStore::open(tmp.path().join("m"), sb.clone()).unwrap();
    let (v1, v2) = (echo_guest("1"), echo_guest("2"));
    let old = store.install("echo", "1", &v1, &sha256_hex(&v1)).unwrap();
    store.install("echo", "2", &v2, &sha256_hex(&v2)).unwrap();
    assert_eq!(sb.run(&old.module, &req("x")).output, "1");
    assert_eq!(sb.run(&store.get("echo").unwrap().module, &req("x")).output, "2");
}

#[test]
fn bad_sha_and_corrupt_modules_leave_active_untouched_and_boot_recovers_from_prev() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let dir = tmp.path().join("m");
    let store = ModuleStore::open(&dir, sb.clone()).unwrap();
    let (v1, v2) = (echo_guest("1"), echo_guest("2"));
    store.install("echo", "1", &v1, &sha256_hex(&v1)).unwrap();
    assert!(store.install("echo", "2", &v2, &sha256_hex(&v1)).is_err());
    assert!(
        store
            .install("echo", "2", b"not wasm", &sha256_hex(b"not wasm"))
            .is_err()
    );
    assert_eq!(store.get("echo").unwrap().version, "1");

    store.install("echo", "2", &v2, &sha256_hex(&v2)).unwrap();
    std::fs::write(dir.join("echo.wasm"), b"corrupt").unwrap();
    let reopened = ModuleStore::open(&dir, sb.clone()).unwrap();
    let m = reopened.get("echo").expect("recovered from .prev");
    assert_eq!(sb.run(&m.module, &req("x")).output, "1");
    assert_eq!(m.version, "1");
}

#[test]
fn monitor_wasm_collects_host_metrics() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/wasm32-unknown-unknown/wasm/wasm_monitor.wasm");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipping: build wasm_monitor first ({})", path.display());
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let m = load("monitor", &bytes, sb.clone(), tmp.path());
    let out = sb.run(
        &m.module,
        &RunRequest {
            mem_limit_bytes: 8 << 20,
            ..req("collect")
        },
    );
    assert!(out.ok, "{out:?}");
    let v: serde_json::Value = serde_json::from_str(&out.output).unwrap();
    assert!(
        v["mem_total_kb"].as_u64().unwrap() > 0 && v["disk_total"].as_u64().unwrap() > 0,
        "{v}"
    );
    assert!(sb.run(&m.module, &req("bogus")).error.contains("unknown op"));
}

fn call(
    sb: &std::sync::Arc<host_runner::sandbox::Sandbox>,
    tmp: &std::path::Path,
    import: &str,
    json: String,
) -> host_runner::sandbox::RunOutcome {
    let m = load(import, &primitive_guest(import), sb.clone(), tmp);
    sb.run(
        &m.module,
        &RunRequest {
            args_json: json,
            ..req("x")
        },
    )
}

#[test]
fn fs_primitive_reads_lists_and_atomically_writes_inside_its_roots_only() {
    let tmp = tempfile::tempdir().unwrap();
    let sb = sandbox(64 << 20, tmp.path());
    let file = tmp.path().join("traefik.yml");

    let w = call(
        &sb,
        tmp.path(),
        "fs_write",
        format!(r#"{{"path":"{}","content":"a: 1\n"}}"#, file.display()),
    );
    assert!(w.ok && w.output == "5", "{w:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a: 1\n");
    let r = call(
        &sb,
        tmp.path(),
        "fs_read",
        format!(r#"{{"path":"{}"}}"#, file.display()),
    );
    assert!(r.ok && r.output == "a: 1\n", "{r:?}");
    let l = call(
        &sb,
        tmp.path(),
        "fs_list",
        format!(r#"{{"path":"{}"}}"#, tmp.path().display()),
    );
    assert!(l.ok && l.output.contains("traefik.yml"), "{l:?}");
    // No `.tmp` siblings survive a write.
    assert!(
        !std::fs::read_dir(tmp.path())
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp"))
    );

    for (import, json) in [
        ("fs_read", r#"{"path":"/etc/passwd"}"#.to_string()),
        ("fs_write", r#"{"path":"/etc/oxide-escape","content":"x"}"#.to_string()),
        (
            "fs_write",
            format!(r#"{{"path":"{}/../escape","content":"x"}}"#, tmp.path().display()),
        ),
        ("fs_list", r#"{"path":"/"}"#.to_string()),
    ] {
        let out = call(&sb, tmp.path(), import, json.clone());
        assert!(
            !out.ok && out.error.contains("allowed roots") || out.error.contains("`..`"),
            "{import} {json}: {out:?}"
        );
    }
    assert!(!std::path::Path::new("/etc/oxide-escape").exists());
}

#[test]
fn unix_http_primitive_talks_to_allow_listed_sockets_and_loopback_only() {
    use std::io::{Read, Write};
    let tmp = tempfile::tempdir().unwrap();
    let sock = tmp.path().join("docker.sock");
    let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let mut s = conn.unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap();
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = if head.starts_with("GET /containers/json") {
                r#"[{"Id":"abc"}]"#
            } else {
                "{}"
            };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    });
    let allowed = sock.clone();
    let sb = sandbox_with(64 << 20, tmp.path(), move |c| c.policy.unix_sockets = vec![allowed]);

    let ok = call(
        &sb,
        tmp.path(),
        "unix_http",
        format!(r#"{{"socket":"{}","path":"/containers/json"}}"#, sock.display()),
    );
    assert!(ok.ok, "{ok:?}");
    let v: serde_json::Value = serde_json::from_str(&ok.output).unwrap();
    assert_eq!(
        (v["status"].as_u64(), v["body"].as_str()),
        (Some(200), Some(r#"[{"Id":"abc"}]"#))
    );

    for json in [
        r#"{"socket":"/var/run/docker.sock","path":"/info"}"#.to_string(),
        r#"{"host":"10.255.255.1:80","path":"/"}"#.to_string(),
        format!(r#"{{"socket":"{}","host":"127.0.0.1:1","path":"/"}}"#, sock.display()),
    ] {
        let out = call(&sb, tmp.path(), "unix_http", json.clone());
        assert!(!out.ok, "{json}: {out:?}");
    }
}

#[test]
fn git_accepts_only_the_safe_directory_pair_inside_its_roots() {
    use host_runner::capabilities::exec::{ExecError, ExecRequest, Policy, validate};

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("apps");
    std::fs::create_dir_all(root.join("1")).unwrap();
    std::os::unix::fs::symlink(tmp.path(), root.join("escape")).unwrap();
    let policy = Policy {
        fs_roots: vec![root.clone()],
        ..Default::default()
    };
    let denied = |args: &[&str]| {
        let request = ExecRequest {
            program: "git".into(),
            args: args.iter().map(ToString::to_string).collect(),
            stdin: None,
            timeout_ms: None,
            cwd: None,
            stream: false,
        };
        matches!(validate(&policy, &request), Err(ExecError::Denied(_)))
    };
    let dir = root.join("1").display().to_string();
    let safe = format!("safe.directory={dir}");
    let outside = tmp.path().display().to_string();
    let linked = root.join("escape").display().to_string();
    let parent = format!("{dir}/../..");

    assert!(!denied(&["-c", &safe, "-C", &dir, "fetch", "--", "origin"]));
    for directory in [&outside, &linked, &parent] {
        let config = format!("safe.directory={directory}");
        assert!(denied(&["-c", &config, "-C", directory, "fetch"]), "{directory}");
    }
    assert!(denied(&["-c", "safe.directory=*", "-C", &dir, "fetch"]));
    assert!(denied(&["-c", "core.sshCommand=x", "-C", &dir, "fetch"]));
    assert!(denied(&["-c", &safe, "-C", &dir, "-c", "core.sshCommand=x", "fetch"]));
    assert!(denied(&["-c", &safe, "-C", &dir, "config"]));
    assert!(denied(&["-c", &safe, "-C", &dir]));
}

fn request(program: &str, args: &[&str]) -> host_runner::capabilities::exec::ExecRequest {
    host_runner::capabilities::exec::ExecRequest {
        program: program.into(),
        args: args.iter().map(ToString::to_string).collect(),
        stdin: None,
        timeout_ms: None,
        cwd: None,
        stream: false,
    }
}

fn is_denied(policy: &host_runner::capabilities::exec::Policy, program: &str, args: &[&str]) -> bool {
    use host_runner::capabilities::exec::{ExecError, validate};
    matches!(validate(policy, &request(program, args)), Err(ExecError::Denied(_)))
}

#[test]
fn git_accepts_repository_credentials_only_in_the_forms_the_panel_sends() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("apps");
    std::fs::create_dir_all(root.join("1")).unwrap();
    let policy = host_runner::capabilities::exec::Policy {
        fs_roots: vec![root.clone()],
        ..Default::default()
    };
    let dir = root.join("1").display().to_string();
    let safe = format!("safe.directory={dir}");
    let key = root.join("keys").join("git-1").display().to_string();
    let ssh = format!("core.sshCommand=ssh -i '{key}' -o StrictHostKeyChecking=accept-new");
    let bearer = "http.extraHeader=Authorization: Bearer abc";

    assert!(!is_denied(
        &policy,
        "git",
        &["-c", bearer, "clone", "--branch", "main", "https://x/y.git", &dir]
    ));
    assert!(!is_denied(
        &policy,
        "git",
        &["-c", &safe, "-C", &dir, "-c", bearer, "fetch", "--", "u", "main"]
    ));
    assert!(!is_denied(&policy, "git", &["-c", &ssh, "clone", "git@x:y.git", &dir]));
    assert!(!is_denied(
        &policy,
        "git",
        &["-c", &safe, "-C", &dir, "-c", bearer, "submodule", "update", "--init"]
    ));

    let outside_key = "core.sshCommand=ssh -i '/etc/shadow' -o StrictHostKeyChecking=accept-new";
    let injected = format!("core.sshCommand=ssh -i '{key}' -o ProxyCommand=id -o StrictHostKeyChecking=accept-new");
    assert!(is_denied(&policy, "git", &["-c", outside_key, "clone", "u"]));
    assert!(is_denied(&policy, "git", &["-c", &injected, "clone", "u"]));
    assert!(is_denied(
        &policy,
        "git",
        &["-c", "http.extraHeader=X-Evil: 1", "clone", "u"]
    ));
    assert!(is_denied(&policy, "git", &["-c", bearer, "-c", &ssh, "clone", "u"]));
    assert!(is_denied(
        &policy,
        "git",
        &["-c", &safe, "-C", &dir, "submodule", "foreach", "id"]
    ));
    assert!(is_denied(&policy, "git", &["-c", &safe, "-C", &dir, "submodule"]));
}

#[test]
fn env_only_wraps_allowed_programs_and_safe_variables() {
    use host_runner::capabilities::exec::{Policy, split_env};

    let policy = Policy::default();
    let (vars, inner) = split_env(&request("env", &["A=1", "B=x=y", "docker", "compose", "up"])).unwrap();
    assert_eq!(
        vars,
        [("A".to_string(), "1".to_string()), ("B".to_string(), "x=y".to_string())]
    );
    let inner = inner.unwrap();
    assert_eq!((inner.program.as_str(), inner.args.len()), ("docker", 2));

    assert!(!is_denied(&policy, "env", &["A=1", "docker", "version"]));
    for denied in [
        &["A=1"][..],
        &[][..],
        &["A=1", "sh", "-c", "id"][..],
        &["A=1", "env", "B=1", "docker", "ps"][..],
        &["LD_PRELOAD=/x.so", "docker", "ps"][..],
        &["PATH=/tmp", "docker", "ps"][..],
        &["DOCKER_HOST=tcp://evil", "docker", "ps"][..],
        &["GIT_SSH_COMMAND=id", "git", "fetch"][..],
        &["1A=1", "docker", "ps"][..],
        &["A=1", "docker", "system", "prune"][..],
    ] {
        assert!(is_denied(&policy, "env", denied), "{denied:?}");
    }
}

#[test]
fn buildpack_tools_may_only_build() {
    let tmp = tempfile::tempdir().unwrap();
    let policy = host_runner::capabilities::exec::Policy {
        tee_prefixes: vec![tmp.path().to_path_buf()],
        ..Default::default()
    };
    let plan = format!("{}/railpack-plan.json", tmp.path().display());

    for tool in ["nixpacks", "pack"] {
        assert!(is_denied(&policy, tool, &["config"]), "{tool}");
        assert!(is_denied(&policy, tool, &[]), "{tool}");
    }
    assert!(is_denied(&policy, "railpack", &["build", "."]));
    assert!(is_denied(
        &policy,
        "railpack",
        &["prepare", ".", "--plan-out", "/etc/plan.json"]
    ));
    // Allowed arguments reach the lookup of the binary, which is absent on a test machine.
    let reaches_lookup = |program: &str, args: &[&str]| {
        matches!(
            host_runner::capabilities::exec::validate(&policy, &request(program, args)),
            Ok(_) | Err(host_runner::capabilities::exec::ExecError::Spawn(_))
        )
    };
    assert!(reaches_lookup("nixpacks", &["build", "/src", "--name", "app"]));
    assert!(reaches_lookup("pack", &["build", "app", "--path", "/src"]));
    assert!(reaches_lookup("railpack", &["prepare", "/src", "--plan-out", &plan]));
}

fn toolbox_policy(root: &std::path::Path) -> host_runner::capabilities::exec::Policy {
    host_runner::capabilities::exec::Policy {
        tee_prefixes: vec![root.to_path_buf()],
        toolbox: Some(host_runner::capabilities::toolbox::Toolbox {
            image: "openoxide-toolbox:latest".into(),
            container: "openoxide-toolbox".into(),
        }),
        ..Default::default()
    }
}

#[test]
fn rclone_reaches_only_the_panel_remotes_and_staged_files() {
    let tmp = tempfile::tempdir().unwrap();
    let policy = toolbox_policy(tmp.path());
    let staged = format!("{}/volume.tar", tmp.path().display());
    let allowed = |args: &[&str]| !is_denied(&policy, "rclone", args);

    assert!(allowed(&["version"]));
    assert!(allowed(&[
        "lsf",
        "--files-only",
        "--format=pst",
        "--separator=\t",
        "dest_s3:bucket/p/"
    ]));
    assert!(allowed(&["delete", "dest_s3:bucket/p/one.tar"]));
    assert!(allowed(&["copyto", &staged, "dest_s3:bucket/p/one.tar"]));
    assert!(allowed(&["copyto", "src_s3:bucket/p/one.tar", &staged]));

    assert!(!allowed(&["config", "show"]));
    assert!(!allowed(&["sync", "dest_s3:a", "dest_s3:b"]));
    assert!(!allowed(&["lsf", "--config=/etc/shadow", "dest_s3:b"]));
    assert!(!allowed(&["lsf", "--log-file=/etc/cron.d/x", "dest_s3:b"]));
    assert!(!allowed(&["lsf", "-P", "dest_s3:b"]));
    assert!(!allowed(&["lsf", "/etc"]));
    assert!(!allowed(&["lsf", "other:bucket"]));
    assert!(!allowed(&["delete", "/etc/passwd"]));
    assert!(!allowed(&["copyto", "/etc/shadow", "dest_s3:bucket/x"]));
    assert!(!allowed(&[
        "copyto",
        &format!("{}/../etc/shadow", tmp.path().display()),
        "dest_s3:x"
    ]));
}

#[test]
fn a_database_dump_is_staged_inside_the_data_roots_and_exec_ed_in_the_container() {
    let policy = toolbox_policy(std::path::Path::new("/opt/openoxide"));
    let staged = "/opt/openoxide/db/1/data/.openoxide-dump-1f";

    assert!(!is_denied(
        &policy,
        "docker",
        &[
            "container",
            "exec",
            "-i",
            "-e",
            "MYSQL_PWD=x",
            "abc123",
            "sh",
            "-c",
            "pg_dump > /tmp/x"
        ]
    ));
    assert!(!is_denied(
        &policy,
        "rclone",
        &["copyto", staged, "dest_s3:bucket/db/one.dump.gz"]
    ));
    assert!(!is_denied(
        &policy,
        "rclone",
        &["copyto", "src_s3:bucket/db/one.dump.gz", staged]
    ));
    assert!(!is_denied(&policy, "rm", &["-f", staged]));

    assert!(is_denied(
        &policy,
        "rclone",
        &["copyto", "/etc/shadow", "dest_s3:bucket/x"]
    ));
    assert!(is_denied(&policy, "rm", &["-f", "/etc/passwd"]));
    assert!(is_denied(&policy, "sh", &["-c", "pg_dump"]));
}

#[test]
fn rclone_remotes_are_defined_only_through_safe_environment_variables() {
    let tmp = tempfile::tempdir().unwrap();
    let policy = toolbox_policy(tmp.path());
    let run = |vars: &[&str]| {
        let mut args: Vec<&str> = vars.to_vec();
        args.extend(["rclone", "lsf", "dest_s3:bucket"]);
        is_denied(&policy, "env", &args)
    };

    assert!(!run(&[
        "RCLONE_CONFIG_DEST_S3_TYPE=s3",
        "RCLONE_CONFIG_DEST_S3_ACCESS_KEY_ID=AKIA",
        "RCLONE_CONFIG_DEST_S3_SECRET_ACCESS_KEY=secret",
    ]));
    assert!(!run(&[
        "RCLONE_CONFIG_SRC_SFTP_TYPE=sftp",
        "RCLONE_CONFIG_SRC_SFTP_KEY_FILE=/k"
    ]));
    assert!(run(&["RCLONE_CONFIG=/etc/shadow"]));
    assert!(run(&["RCLONE_PASSWORD_COMMAND=id"]));
    assert!(run(&["RCLONE_CONFIG_DEST_X_TYPE=local"]));
    assert!(run(&["RCLONE_CONFIG_DEST_X_TYPE=alias"]));
    assert!(run(&["RCLONE_CONFIG_DEST_SFTP_SSH=sh -c id"]));
    assert!(run(&["RCLONE_CONFIG_DEST_SFTP_MD5SUM_COMMAND=id"]));
    assert!(run(&["RCLONE_CONFIG_OTHER_S3_TYPE=s3"]));
}

#[test]
fn openssl_only_inspects_pem_from_stdin() {
    let tmp = tempfile::tempdir().unwrap();
    let policy = toolbox_policy(tmp.path());

    assert!(!is_denied(&policy, "openssl", &["x509", "-noout", "-enddate"]));
    assert!(!is_denied(&policy, "openssl", &["x509", "-pubkey", "-noout"]));
    assert!(!is_denied(&policy, "openssl", &["pkey", "-pubout"]));
    assert!(!is_denied(&policy, "openssl", &["version"]));

    for args in [
        &[][..],
        &["req", "-new"][..],
        &["genrsa"][..],
        &["x509", "-in", "/etc/shadow", "-noout"][..],
        &["x509", "-out", "/etc/cron.d/x"][..],
        &["pkey", "-pubout", "-passin", "pass:x"][..],
        &["x509", "-engine", "evil"][..],
        &["version", "-a"][..],
    ] {
        assert!(is_denied(&policy, "openssl", args), "{args:?}");
    }
}
