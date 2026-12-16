//! `exec_task` forwards output as the process writes it instead of buffering until exit.

mod common;
use agent_grpc::v1::*;
use common::*;
use tokio_stream::StreamExt;

#[tokio::test]
async fn exec_task_emits_several_stdout_frames_before_exit() {
    let mut h = start_host(false).await;
    let dest = h.root.join("big.txt");
    let payload = vec![b'x'; 256 * 1024];
    let mut stream = h
        .client
        .exec_task(ExecTaskRequest {
            command: format!("tee {}", dest.display()),
            stdin: payload.clone(),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let mut stdout_frames = 0;
    let mut bytes = 0;
    let mut exit = None;
    while let Some(frame) = stream.next().await {
        let frame = frame.unwrap();
        assert!(exit.is_none(), "no frames may follow Exit");
        if frame.kind == ExecTaskOutputKind::ExecTaskOutputStdout as i32 {
            stdout_frames += 1;
            bytes += frame.data.len();
        } else if frame.kind == ExecTaskOutputKind::ExecTaskOutputExit as i32 {
            exit = Some(frame.exit_code);
        }
    }
    assert!(stdout_frames > 1, "got {stdout_frames} stdout frames");
    assert_eq!(bytes, payload.len());
    assert_eq!(exit, Some(0));
}
