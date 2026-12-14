//! Real Postgres and MinIO containers on the local Docker daemon. Run with
//! `cargo test --test backup_e2e -- --ignored --test-threads=1`.

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use app::jobs::service_backup::{dump_database, restore_database};
use app::services::deploy::DatabaseDump;
use async_trait::async_trait;
use os::exec::{
    AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent, LocalExecutor,
};
use platform::utils::backup::database::{ContainerTarget, DatabaseDumper, DbCredentials, S3Destination, Scratch};
use tokio::sync::mpsc;

const POSTGRES: &str = "postgres:16-alpine";
const MINIO: &str = "cgr.dev/chainguard/minio:latest";
const SERVICE: &str = "openoxide-svc-910001";

/// Runs the agent's programs directly on this machine, like `openoxide-host` does without a toolbox.
#[derive(Debug)]
struct LocalProcesses;

#[async_trait]
impl AgentTransport for LocalProcesses {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let done = tokio::process::Command::new(&request.program)
            .args(&request.args)
            .output()
            .await
            .map_err(|e| os::exec::ExecError::Agent(e.to_string()))?;
        let _ = output.send(ExecStreamEvent::Stdout(done.stdout)).await;
        let _ = output.send(ExecStreamEvent::Stderr(done.stderr)).await;
        Ok(done.status.code().unwrap_or(1))
    }
}

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker").args(args).output().expect("docker");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Removes the containers and directories a run created, even when it panics.
struct Cleanup(Vec<String>, std::path::PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for name in &self.0 {
            docker(&["rm", "-f", name]);
        }
        let mount = format!("{}:/x", self.1.display());
        docker(&[
            "run",
            "--rm",
            "-v",
            &mount,
            "alpine",
            "rm",
            "-rf",
            "/x/pg",
            "/x/minio",
            "/x/scratch",
        ]);
    }
}

fn psql(sql: &str) -> String {
    docker(&["exec", SERVICE, "psql", "-U", "app", "-d", "shop", "-tAc", sql])
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn round_trip(executor: CommandExecutor, scratch_host: &str, tag: &str) {
    let object = format!("database-backups/e2e-{tag}/one.dump.gz");
    let dump = DatabaseDump {
        dumper: DatabaseDumper::Postgres {
            creds: DbCredentials {
                user: "app".into(),
                password: "pw".into(),
                database: "shop".into(),
            },
            target: ContainerTarget {
                service_name: SERVICE.into(),
            },
        },
        scratch: Some(Scratch {
            host_dir: scratch_host.into(),
            container_dir: "/scratch".into(),
        }),
        compose: None,
    };
    let destination = S3Destination {
        access_key: "minioadmin".into(),
        secret_key: "minioadmin-secret".into(),
        bucket: "backups".into(),
        region: "us-east-1".into(),
        endpoint: format!("http://127.0.0.1:{}", std::env::var("E2E_MINIO_PORT").unwrap()),
        provider: Some("MINIO".into()),
        passphrase: None,
    };

    psql("DROP TABLE IF EXISTS orders; CREATE TABLE orders(id int); INSERT INTO orders SELECT generate_series(1, 250)");
    let warning = dump_database(&executor, &dump, &destination, &object, 1).await.unwrap();
    assert_eq!(warning, None);
    let staged = docker(&["exec", SERVICE, "ls", "-A", "/scratch"]);
    assert!(
        !staged.contains(".openoxide-dump-"),
        "staged dump was not removed: {staged}"
    );

    psql("DELETE FROM orders; INSERT INTO orders VALUES (1)");
    assert_eq!(psql("SELECT count(*) FROM orders"), "1");
    restore_database(&executor, &dump, &destination, &object).await.unwrap();
    assert_eq!(psql("SELECT count(*) FROM orders"), "250");

    let broken = DatabaseDump {
        dumper: DatabaseDumper::Postgres {
            creds: DbCredentials {
                user: "app".into(),
                password: "pw".into(),
                database: "missing".into(),
            },
            target: ContainerTarget {
                service_name: SERVICE.into(),
            },
        },
        scratch: dump.scratch.clone(),
        compose: None,
    };
    let failed = format!("database-backups/e2e-{tag}/failed.dump.gz");
    assert!(
        dump_database(&executor, &broken, &destination, &failed, 1)
            .await
            .is_err()
    );
    let listing = docker(&[
        "run",
        "--rm",
        "-v",
        &format!("{}:/x", std::env::var("E2E_MINIO_DIR").unwrap()),
        "alpine",
        "ls",
        &format!("/x/backups/database-backups/e2e-{tag}"),
    ]);
    assert!(
        listing.contains("one.dump.gz") && !listing.contains("failed"),
        "{listing}"
    );
}

#[tokio::test]
#[ignore = "needs Docker and the postgres:16-alpine and minio images"]
async fn a_live_postgres_dump_round_trips_through_minio_over_pipes_and_over_the_staged_agent_path() {
    let root = tempfile::tempdir().unwrap();
    let minio_dir = root.path().join("minio");
    let pg_dir = root.path().join("pg");
    std::fs::create_dir_all(minio_dir.join("backups")).unwrap();
    std::fs::create_dir_all(&pg_dir).unwrap();
    // The data directory belongs to the postgres user, so the host-readable scratch directory is separate.
    let scratch = root.path().join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let minio_name = "openoxide-e2e-minio";
    let _cleanup = Cleanup(vec![SERVICE.into(), minio_name.into()], root.path().to_path_buf());
    let port = free_port().to_string();
    // SAFETY: the test runs single-threaded before any other thread reads these.
    unsafe {
        std::env::set_var("E2E_MINIO_PORT", &port);
        std::env::set_var("E2E_MINIO_DIR", &minio_dir);
    }

    docker(&[
        "run",
        "-d",
        "--name",
        minio_name,
        "-p",
        &format!("127.0.0.1:{port}:9000"),
        "-e",
        "MINIO_ROOT_USER=minioadmin",
        "-e",
        "MINIO_ROOT_PASSWORD=minioadmin-secret",
        "-v",
        &format!("{}:/data", minio_dir.display()),
        "--user",
        "root",
        MINIO,
        "server",
        "/data",
    ]);
    docker(&[
        "run",
        "-d",
        "--name",
        SERVICE,
        "-e",
        "POSTGRES_USER=app",
        "-e",
        "POSTGRES_PASSWORD=pw",
        "-e",
        "POSTGRES_DB=shop",
        "-v",
        &format!("{}:/var/lib/postgresql/data", pg_dir.display()),
        "-v",
        &format!("{}:/scratch", scratch.display()),
        POSTGRES,
    ]);
    for _ in 0..60 {
        if psql("SELECT 1") == "1" {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert_eq!(psql("SELECT 1"), "1", "postgres did not start");

    round_trip(
        CommandExecutor::Local(LocalExecutor::new()),
        scratch.to_str().unwrap(),
        "pipe",
    )
    .await;
    round_trip(
        CommandExecutor::Agent(AgentExecutor::new(Arc::new(LocalProcesses))),
        scratch.to_str().unwrap(),
        "agent",
    )
    .await;
}
