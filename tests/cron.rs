use std::sync::{Arc, Mutex};

use app::console::{is_due, is_due_in};
use app::jobs::run_schedule::{Finished, run_in_containers, running_task_nodes};
use app::models::{Project, Schedule, ScheduleStatus, Server, Service, ServiceKind, User};
use app::services::deploy::swarm::rollout::Task;
use async_trait::async_trait;
use laravel::model::create;
use laravel::testing::prelude::*;
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;

#[test]
fn cron_expressions_match_their_minute() {
    // 2026-01-05 (a Monday) 02:00:30 UTC.
    let at = 1_767_578_430;

    assert!(is_due("0 2 * * *", at));
    assert!(is_due("*/5 * * * *", at));
    assert!(is_due("0 2 1 * 1", at));
    assert!(!is_due("1 2 * * *", at));
    assert!(!is_due("0 2 1 * 2", at));
    assert!(!is_due("not a cron", at));
}

#[test]
fn cron_expressions_are_read_in_their_time_zone() {
    // 2026-01-05 02:00:30 UTC is 07:30:30 in India.
    let at = 1_767_578_430;

    assert!(is_due_in("30 7 * * *", "Asia/Kolkata", at));
    assert!(!is_due_in("0 2 * * *", "Asia/Kolkata", at));
}

fn task(node: &str, desired: &str, current: &str) -> Task {
    Task {
        id: format!("t-{node}-{current}"),
        name: "svc_app.1".into(),
        image: "img".into(),
        node: node.into(),
        desired_state: desired.into(),
        current_state: current.into(),
        error: String::new(),
    }
}

#[test]
fn a_swarm_schedule_picks_one_running_task_or_every_node() {
    let tasks = vec![
        task("old", "Shutdown", "Shutdown 2 minutes ago"),
        task("node-a", "Running", "Running 5 minutes ago"),
        task("node-a", "Running", "Running 5 minutes ago"),
        task("node-b", "Running", "Running 1 minute ago"),
        task("node-c", "Running", "Starting 3 seconds ago"),
    ];

    assert_eq!(running_task_nodes(&tasks, false), ["node-a"]);
    assert_eq!(running_task_nodes(&tasks, true), ["node-a", "node-b"]);
    assert!(running_task_nodes(&tasks[..1], true).is_empty());
}

#[test]
fn merged_node_results_fail_when_any_node_failed() {
    let ok = |output: &str| Finished {
        status: ScheduleStatus::Succeeded,
        exit_code: Some(0),
        output: output.into(),
    };
    let bad = Finished {
        status: ScheduleStatus::Failed,
        exit_code: Some(2),
        output: "boom".into(),
    };

    let all_ok = Finished::merge(vec![("a".into(), ok("one")), ("b".into(), ok("two"))]);
    assert_eq!(all_ok.status, ScheduleStatus::Succeeded);
    assert_eq!(all_ok.exit_code, Some(0));
    assert_eq!(all_ok.output, "[a] one\n[b] two");

    let mixed = Finished::merge(vec![("a".into(), ok("one")), ("b".into(), bad)]);
    assert_eq!(mixed.status, ScheduleStatus::Failed);
    assert_eq!(mixed.exit_code, Some(2));
}

/// A node running two replicas of the service.
#[derive(Debug, Default)]
struct TwoReplicas {
    commands: Mutex<Vec<String>>,
}

#[async_trait]
impl AgentTransport for TwoReplicas {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!("{} {}", request.program, request.args.join(" "));
        if !line.contains(" exec ") {
            let rows = concat!(
                r#"{"ID":"aaa111","Names":"svc_app.1","State":"running"}"#,
                "\n",
                r#"{"ID":"bbb222","Names":"svc_app.2","State":"running"}"#,
                "\n"
            );
            let _ = output.send(ExecStreamEvent::Stdout(rows.as_bytes().to_vec())).await;
        }
        self.commands.lock().unwrap().push(line);
        Ok(0)
    }
}

async fn run_on_two_replicas(all: bool) -> laravel::Result<(Finished, Vec<String>)> {
    let owner = create!(User {
        name: "Cron User",
        email: format!("cron-{all}@example.com"),
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.3",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "jobs",
        slug: format!("jobs-{}", owner.id),
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "worker",
        kind: ServiceKind::App,
    })
    .await?;
    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(service.id),
        name: "tick",
        cron_expression: "0 0 * * *",
        command: "php artisan schedule:run",
        service_name: Some("app"),
        all_replicas: all,
    })
    .await?;
    let docker = Arc::new(TwoReplicas::default());
    let executor = CommandExecutor::Agent(AgentExecutor::new(docker.clone()));
    let finished = run_in_containers(&executor, &service, "app", &schedule, "run1", schedule.all_replicas).await;
    let commands = docker.commands.lock().unwrap().clone();

    Ok((finished, commands))
}

#[laravel::test]
async fn single_task_execution_runs_in_the_first_container_only(_app: Application) -> laravel::Result<()> {
    let (finished, commands) = run_on_two_replicas(false).await?;

    assert_eq!(finished.status, ScheduleStatus::Succeeded);
    let execs: Vec<_> = commands.iter().filter(|line| line.contains(" exec ")).collect();
    assert_eq!(execs.len(), 1);
    assert!(execs[0].contains("aaa111"));
    Ok(())
}

#[laravel::test]
async fn all_replicas_runs_in_every_container_on_the_node(_app: Application) -> laravel::Result<()> {
    let (finished, commands) = run_on_two_replicas(true).await?;

    assert_eq!(finished.status, ScheduleStatus::Succeeded);
    let execs: Vec<_> = commands.iter().filter(|line| line.contains(" exec ")).collect();
    assert_eq!(execs.len(), 2);
    assert!(execs[0].contains("aaa111") && execs[1].contains("bbb222"));
    assert!(finished.output.contains("[aaa111]") && finished.output.contains("[bbb222]"));
    Ok(())
}

#[laravel::test]
async fn a_stack_schedule_targets_every_replica_of_its_swarm_service(_app: Application) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Stack User",
        email: "stack-cron@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.4",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "stacks",
        slug: format!("stacks-{}", owner.id),
    })
    .await?;
    let stack = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web-stack",
        kind: ServiceKind::Compose,
        compose_type: Some("stack"),
    })
    .await?;
    let compose = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web-compose",
        kind: ServiceKind::Compose,
        compose_type: Some("DOCKER-COMPOSE"),
    })
    .await?;
    assert!(stack.is_stack());
    assert!(!compose.is_stack());

    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(stack.id),
        name: "tick",
        cron_expression: "0 0 * * *",
        command: "true",
        service_name: Some("web"),
        all_replicas: true,
    })
    .await?;
    let docker = Arc::new(TwoReplicas::default());
    let executor = CommandExecutor::Agent(AgentExecutor::new(docker.clone()));
    let finished = run_in_containers(&executor, &stack, "web", &schedule, "run1", true).await;
    let commands = docker.commands.lock().unwrap().clone();

    assert_eq!(finished.status, ScheduleStatus::Succeeded);
    assert!(commands[0].contains(&format!("com.docker.swarm.service.name={}_web", stack.id)));
    assert_eq!(commands.iter().filter(|line| line.contains(" exec ")).count(), 2);
    Ok(())
}

#[laravel::test]
async fn a_service_schedule_stores_and_keeps_all_replicas(app: Application) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Cron User",
        email: "replicas@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.4",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "jobs",
        slug: "jobs-replicas",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "worker",
    })
    .await?;
    let mut form = serde_json::json!({
        "name": "tick",
        "cron_expression": "0 0 * * *",
        "command": "true",
        "service_name": "app",
    });
    let stored = || Schedule::query().filter(Schedule::name.eq("tick")).first_or_fail();

    app.post(format!("/services/{}/schedules", service.id))
        .acting_as(&owner)
        .json(form.clone())
        .await;
    let schedule = stored().await?;
    assert!(!schedule.all_replicas);
    let url = format!("/services/{}/schedules/{}", service.id, schedule.id);

    form["all_replicas"] = true.into();
    app.patch(&url).acting_as(&owner).json(form.clone()).await;
    assert!(stored().await?.all_replicas);

    // Left out, the choice is kept.
    form.as_object_mut().expect("object").remove("all_replicas");
    app.patch(&url).acting_as(&owner).json(form).await;
    assert!(stored().await?.all_replicas);
    Ok(())
}
