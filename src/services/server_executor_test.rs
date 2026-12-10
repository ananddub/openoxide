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
fn container_shells_quote_the_container_name() {
    assert_eq!(
        container_shell_command("web; reboot", "sh"),
        "docker container exec '-i' '-t' 'web; reboot' 'sh'"
    );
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
