use super::*;

#[test]
fn live_host_is_preferred_and_ssh_is_the_default_fallback() {
    assert_eq!(route_for(ServerTransport::Auto, true), Ok(Route::Grpc));
    assert_eq!(route_for(ServerTransport::Agent, true), Ok(Route::Grpc));
    assert_eq!(route_for(ServerTransport::Auto, false), Ok(Route::Ssh));
    assert_eq!(route_for(ServerTransport::Ssh, true), Ok(Route::Ssh));
    assert_eq!(route_for(ServerTransport::Ssh, false), Ok(Route::Ssh));
    assert!(route_for(ServerTransport::Agent, false).is_err());
}

#[test]
fn failures_surface_stderr_then_stdout() {
    let failed = Output {
        code: 2,
        stdout: b"out".to_vec(),
        stderr: b" boom \n".to_vec(),
    };
    assert_eq!(failed.into_success(), Err("Command exited with 2: boom".into()));
    let quiet = Output {
        code: 1,
        stdout: b"only stdout".to_vec(),
        stderr: vec![],
    };
    assert!(quiet.into_success().unwrap_err().ends_with("only stdout"));
    let ok = Output {
        code: 0,
        stdout: b"fine".to_vec(),
        stderr: vec![],
    };
    assert_eq!(ok.into_success().as_deref(), Ok("fine"));
}

#[test]
fn output_keeps_flowing_after_the_stored_head_is_dropped() {
    let mut sent = Delivered::default();
    let line = |n: usize| format!("line {n:08}\n");
    let mut stored = String::new();
    let mut n = 0;
    let mut received = String::new();
    while n < MAX_OUTPUT_BYTES / 13 + 5000 {
        for _ in 0..1000 {
            stored.push_str(&line(n));
            n += 1;
        }
        stored = crate::services::agent::session::append_output(None, &stored);
        received.push_str(&String::from_utf8(new_output(Some(&stored), &mut sent)).unwrap());
    }
    assert!(received.ends_with(&line(n - 1)));
    assert_eq!(received.lines().count(), n);
}
