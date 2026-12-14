//! The gRPC host has no shell: tools must arrive as a program, arguments and stdin.
use async_trait::async_trait;
use oxos::OsCli;
use oxos::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use oxos::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

const CERT: &str = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----";
const KEY: &str = "-----BEGIN PRIVATE KEY-----\nBBBB\n-----END PRIVATE KEY-----";

#[derive(Debug, Default)]
struct Recorder {
    requests: Mutex<Vec<AgentCommandRequest>>,
}

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let reply: &[u8] = match request.args.last().map(String::as_str) {
            Some("-enddate") => b"notAfter=Jan  1 00:00:00 2099 GMT\n",
            _ => b"PUBLIC KEY\n",
        };
        let _ = output.send(ExecStreamEvent::Stdout(reply.to_vec())).await;
        self.requests.lock().unwrap().push(request);
        Ok(0)
    }
}

fn agent() -> (Arc<Recorder>, CommandExecutor) {
    let recorder = Arc::new(Recorder::default());
    (recorder.clone(), CommandExecutor::Agent(AgentExecutor::new(recorder)))
}

#[tokio::test]
async fn certificates_are_checked_through_openssl_stdin_only() {
    let (recorder, executor) = agent();

    let checked = OsCli::new(&executor)
        .crypto()
        .certificate(CERT)
        .validate_with_key(KEY)
        .run()
        .await
        .unwrap();

    assert!(checked.expires_at > 4_000_000_000);
    let requests = recorder.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    for request in requests.iter() {
        assert_eq!(request.program, "openssl");
        assert!(
            request
                .args
                .iter()
                .all(|arg| arg.starts_with('-') || arg == "x509" || arg == "pkey")
        );
    }
    assert_eq!(requests[0].stdin, CERT.as_bytes());
    assert_eq!(requests[1].stdin, KEY.as_bytes());
}

#[tokio::test]
async fn rclone_runs_as_env_and_program_with_the_credentials_in_the_environment() {
    let (recorder, executor) = agent();

    RcloneBuilder::new(RcloneCommand::Delete)
        .source(RcloneTarget::S3 {
            provider: "AWS".into(),
            access_key_id: "AKIA".into(),
            secret_access_key: "secret".into(),
            bucket: "b".into(),
            region: "auto".into(),
            endpoint: String::new(),
            path: "p/one.tar".into(),
            force_path_style: false,
            no_check_bucket: false,
        })
        .execute(&executor)
        .await
        .unwrap();

    let requests = recorder.requests.lock().unwrap();
    assert_eq!(requests[0].program, "env");
    let args = &requests[0].args;
    assert!(args.contains(&"RCLONE_CONFIG_SRC_S3_SECRET_ACCESS_KEY=secret".to_string()));
    assert_eq!(&args[args.len() - 3..], ["rclone", "delete", "src_s3:b/p/one.tar"]);
    assert!(!args.iter().any(|arg| arg.contains('\'') || arg == "-c"));
}
