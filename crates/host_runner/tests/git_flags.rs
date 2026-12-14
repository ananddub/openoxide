//! The git command lines a deploy sends, built by the real `os` builders and checked by the host
//! policy. Global flags (`-c`, `-C`) come before the subcommand and must not be mistaken for it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use host_runner::capabilities::exec::{ExecError, ExecRequest, Policy, validate};
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use os::git::GitCli;
use os::git::types::GitAuth;
use tokio::sync::mpsc;

#[derive(Debug, Default)]
struct Recorder(Mutex<Vec<AgentCommandRequest>>);

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, _: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.0.lock().unwrap().push(request);
        Ok(0)
    }
}

fn check(policy: &Policy, args: &[String]) -> Result<(), ExecError> {
    let request = ExecRequest {
        program: "git".into(),
        args: args.to_vec(),
        stdin: None,
        timeout_ms: None,
        cwd: None,
        stream: false,
    };
    match validate(policy, &request) {
        // A machine without git still proves the arguments passed the policy.
        Ok(_) | Err(ExecError::Spawn(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn deploy_commands(root: &Path, auth: Option<GitAuth>) -> Vec<Vec<String>> {
    let recorder = Arc::new(Recorder::default());
    let git = GitCli::from_executor(CommandExecutor::Agent(AgentExecutor::new(recorder.clone())));
    let dir = root.join("1").display().to_string();
    let url = "https://example.com/app.git";
    let repository = git.clone(url);
    let mut clone = repository.branch("main").destination(&dir);
    let checkout = GitCli::from_executor(CommandExecutor::Agent(AgentExecutor::new(recorder.clone())))
        .with_repository(dir.as_str());
    let mut fetch = checkout.fetch().end_of_options().remote(url).refspec("main");
    let mut update = checkout.submodule().update().init().recursive();
    if let Some(auth) = auth {
        clone = clone.auth(auth.clone());
        fetch = fetch.auth(auth.clone());
        update = update.auth(auth);
    }

    clone.run().await.unwrap();
    fetch.run().await.unwrap();
    checkout
        .checkout()
        .force()
        .create_or_reset("main")
        .start_point("FETCH_HEAD")
        .run()
        .await
        .unwrap();
    update.run().await.unwrap();
    checkout.rev_parse("HEAD").await.unwrap();

    let requests = recorder.0.lock().unwrap();
    requests.iter().map(|request| request.args.clone()).collect()
}

fn policy(root: &Path) -> Policy {
    Policy {
        fs_roots: vec![root.to_path_buf()],
        ..Default::default()
    }
}

#[tokio::test]
async fn every_deploy_git_command_passes_with_and_without_credentials() {
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("keys/git-1").display().to_string();
    let auths = [
        None,
        Some(GitAuth::Token("abc".into())),
        Some(GitAuth::Token("user:app-password".into())),
        Some(GitAuth::SshKey(key)),
    ];

    for auth in auths {
        let commands = deploy_commands(tmp.path(), auth.clone()).await;
        assert_eq!(commands.len(), 5);
        for args in commands {
            check(&policy(tmp.path()), &args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
    }
}

#[tokio::test]
async fn an_authenticated_fetch_carries_two_config_flags_before_the_subcommand() {
    let tmp = tempfile::tempdir().unwrap();
    let commands = deploy_commands(tmp.path(), Some(GitAuth::Token("abc".into()))).await;

    let fetch = &commands[1];
    let flags: Vec<&str> = fetch.iter().take(7).map(String::as_str).collect();
    assert_eq!((flags[0], flags[2], flags[4], flags[6]), ("-c", "-C", "-c", "fetch"));
    assert_eq!(commands[0][0], "-c");
    assert_eq!(commands[0][2], "clone");
}

#[test]
fn leading_flags_do_not_widen_what_git_may_run() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("1").display().to_string();
    let safe = format!("safe.directory={dir}");
    let bearer = "http.extraHeader=Authorization: Bearer abc";

    for args in [
        &["-c", bearer, "config", "--global", "x", "y"][..],
        &["-c", &safe, "-C", &dir, "-c", bearer, "push"],
        &["-c", "alias.fetch=!id", "-C", &dir, "fetch"],
        &["-c", "core.hooksPath=/tmp", "clone", "u"],
        &["-c", "protocol.ext.allow=always", "clone", "ext::sh -c id"],
        &["-ccore.pager=id", "fetch"],
        &["--git-dir", "/etc", "fetch"],
        &["--exec-path=/tmp", "fetch"],
        &["-C", &dir, "fetch"],
        &["-c", bearer],
        &["-c"],
    ] {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        assert!(
            matches!(check(&policy(tmp.path()), &args), Err(ExecError::Denied(_))),
            "{args:?}"
        );
    }
}
