use std::sync::{Arc, Mutex};

use app::jobs::RunSchedule;
use app::jobs::run_schedule::run_in_container;
use app::models::{
    AuditLog, Project, Schedule, ScheduleScope, ScheduleShell, ScheduleStatus, Server, Service, ServiceKind, User,
};
use async_trait::async_trait;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;

#[laravel::test]
async fn user_can_manage_and_run_schedules(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Schedule User",
        email: "schedule@example.com",
        password: "password123",
    })
    .await?;

    app.get("/schedules").acting_as(&user).await.assert_ok();

    app.post("/schedules")
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "echo-check",
            "cron_expression": "*/5 * * * *",
            "script": "echo hello-schedule\necho again",
            "enabled": true,
        }))
        .await
        .assert_redirect_to("/schedules");

    let schedule = Schedule::query()
        .filter(Schedule::user_id.eq(user.id))
        .first()
        .await?
        .expect("schedule should be created");
    assert_eq!(schedule.scope, ScheduleScope::Panel);
    assert_eq!(schedule.script.as_deref(), Some("echo hello-schedule\necho again"));
    let host = Server::find_or_fail(schedule.server_id.expect("panel host")).await?;
    assert_eq!(host.is_local, Some(true));

    app.post(format!("/schedules/{}/run", schedule.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/schedules");

    let ran = Schedule::find(schedule.id).await?.unwrap();
    assert_eq!(ran.last_status, Some(ScheduleStatus::Failed));
    assert!(ran.last_output.as_deref().unwrap_or("").contains("SSH"));

    app.post(format!("/api/v1/schedules/{}/run", schedule.id))
        .acting_as(&user)
        .await
        .assert_status(202)
        .assert_json_path("status", "failed")
        .assert_json_path("done", true);

    for _ in 0..2 {
        app.patch(format!("/schedules/{}/enabled", schedule.id))
            .acting_as(&user)
            .json(serde_json::json!({ "enabled": false }))
            .await
            .assert_redirect_to("/schedules");

        assert!(!Schedule::find_or_fail(schedule.id).await?.enabled);
    }

    app.patch(format!("/schedules/{}/enabled", schedule.id))
        .acting_as(&user)
        .json(serde_json::json!({}))
        .await
        .assert_invalid(&["enabled"]);

    let logs = AuditLog::query().filter(AuditLog::user_id.eq(user.id)).get().await?;
    assert!(logs.iter().any(|l| l.action == "schedule.created"));
    assert!(logs.iter().any(|l| l.action == "schedule.executed"));

    app.delete(format!("/schedules/{}", schedule.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/schedules");

    assert!(Schedule::find(schedule.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn patching_a_schedule_keeps_the_fields_left_out(app: Application) -> laravel::Result<()> {
    let user = user("partial@example.com").await?;
    let host = panel_host(&user).await?;
    let schedule = create!(Schedule {
        user_id: user.id,
        scope: ScheduleScope::Panel,
        server_id: Some(host.id),
        name: "nightly",
        cron_expression: "0 0 * * *",
        command: "",
        script: Some("true"),
        enabled: false,
    })
    .await?;

    app.patch(format!("/schedules/{}", schedule.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "weekly" }))
        .await
        .assert_redirect_to("/schedules");

    let updated = Schedule::find_or_fail(schedule.id).await?;
    assert_eq!(updated.name, "weekly");
    assert_eq!(updated.script.as_deref(), Some("true"));
    assert_eq!(updated.server_id, Some(host.id));
    assert!(!updated.enabled);

    Ok(())
}

#[laravel::test]
async fn global_schedules_list_host_and_server_scripts_but_never_service_ones(app: Application) -> laravel::Result<()> {
    let owner = user("scoped@example.com").await?;
    let service = service_on_server(&owner).await?;
    let host = panel_host(&owner).await?;
    let node = service.server_id.expect("server");
    for (name, scope, server_id, service_id) in [
        ("svc-job", ScheduleScope::Service, None, Some(service.id)),
        ("panel-job", ScheduleScope::Panel, Some(host.id), None),
        ("node-job", ScheduleScope::Server, Some(node), None),
    ] {
        create!(Schedule {
            user_id: owner.id,
            scope: scope,
            server_id: server_id,
            service_id: service_id,
            name: name,
            cron_expression: "0 0 * * *",
            command: "true",
            script: Some("true"),
        })
        .await?;
    }

    app.get("/schedules")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Schedules")
        .has_count("schedules", 2)
        .equals("schedules.0.name", "node-job")
        .equals("schedules.1.name", "panel-job")
        .has_count("servers", 2);

    // Another user sees none of them.
    let stranger = user("stranger@example.com").await?;
    app.get("/schedules")
        .acting_as(&stranger)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("schedules", 0);

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("schedules", 1)
        .equals("schedules.0.name", "node-job");

    // Service schedules are managed from their service only.
    let svc = Schedule::query()
        .filter(Schedule::name.eq("svc-job"))
        .first_or_fail()
        .await?;
    app.patch(format!("/schedules/{}", svc.id))
        .acting_as(&owner)
        .json(serde_json::json!({ "name": "renamed" }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_server_schedule_is_created_for_an_owned_server_only(app: Application) -> laravel::Result<()> {
    let owner = user("srv-owner@example.com").await?;
    let other = user("srv-other@example.com").await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "edge",
        host: "10.0.0.9",
    })
    .await?;
    let body = serde_json::json!({
        "name": "prune",
        "cron_expression": "0 3 * * *",
        "script": "docker system prune -f",
    });

    app.post(format!("/servers/{}/schedules", server.id))
        .acting_as(&other)
        .json(body.clone())
        .await
        .assert_forbidden();
    app.post(format!("/servers/{}/schedules", server.id))
        .acting_as(&owner)
        .json(body)
        .await
        .assert_status(302);

    let schedule = Schedule::query()
        .filter(Schedule::user_id.eq(owner.id))
        .first_or_fail()
        .await?;
    assert_eq!(schedule.scope, ScheduleScope::Server);
    assert_eq!(schedule.server_id, Some(server.id));

    // No SSH key on the server: the run is recorded as failed rather than lost.
    app.post(format!("/schedules/{}/run", schedule.id))
        .acting_as(&owner)
        .await
        .assert_status(302);
    assert_eq!(
        Schedule::find_or_fail(schedule.id).await?.last_status,
        Some(ScheduleStatus::Failed)
    );

    Ok(())
}

#[laravel::test]
async fn a_global_schedule_targets_the_host_or_an_owned_server(app: Application) -> laravel::Result<()> {
    let owner = user("target-owner@example.com").await?;
    let other = user("target-other@example.com").await?;
    let host = panel_host(&owner).await?;
    let edge = create!(Server {
        user_id: owner.id,
        name: "edge",
        host: "10.0.0.8",
    })
    .await?;
    let foreign = create!(Server {
        user_id: other.id,
        name: "foreign",
        host: "10.0.0.7",
    })
    .await?;
    let body = |name: &str, server_id: Option<u64>| {
        serde_json::json!({
            "name": name,
            "cron_expression": "0 3 * * *",
            "script": "true",
            "server_id": server_id,
        })
    };

    app.post("/schedules")
        .acting_as(&owner)
        .json(body("on-edge", Some(edge.id)))
        .await
        .assert_status(302);
    app.post("/schedules")
        .acting_as(&owner)
        .json(body("on-host", None))
        .await
        .assert_status(302);
    app.post("/schedules")
        .acting_as(&owner)
        .json(body("on-host-id", Some(host.id)))
        .await
        .assert_status(302);
    app.post("/schedules")
        .acting_as(&owner)
        .json(body("on-foreign", Some(foreign.id)))
        .await
        .assert_not_found();

    let find = async |name: &str| Schedule::query().filter(Schedule::name.eq(name)).first_or_fail().await;
    let on_edge = find("on-edge").await?;
    assert_eq!(
        (on_edge.scope, on_edge.server_id),
        (ScheduleScope::Server, Some(edge.id))
    );
    for name in ["on-host", "on-host-id"] {
        let schedule = find(name).await?;
        assert_eq!(
            (schedule.scope, schedule.server_id),
            (ScheduleScope::Panel, Some(host.id))
        );
    }

    // Editing moves a schedule between the host and a server.
    app.patch(format!("/schedules/{}", on_edge.id))
        .acting_as(&owner)
        .json(serde_json::json!({ "server_id": null }))
        .await
        .assert_status(302);
    let moved = Schedule::find_or_fail(on_edge.id).await?;
    assert_eq!((moved.scope, moved.server_id), (ScheduleScope::Panel, Some(host.id)));

    app.patch(format!("/schedules/{}", on_edge.id))
        .acting_as(&owner)
        .json(serde_json::json!({ "server_id": edge.id }))
        .await
        .assert_status(302);
    let moved = Schedule::find_or_fail(on_edge.id).await?;
    assert_eq!((moved.scope, moved.server_id), (ScheduleScope::Server, Some(edge.id)));

    Ok(())
}

#[laravel::test]
async fn a_pending_run_is_pollable_and_not_queued_twice(app: Application) -> laravel::Result<()> {
    let owner = user("runner@example.com").await?;
    let other = user("stranger@example.com").await?;
    let service = service_on_server(&owner).await?;
    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(service.id),
        name: "once",
        cron_expression: "0 0 * * *",
        command: "true",
    })
    .await?;
    let queue = queue::fake();
    let url = format!("/api/v1/schedules/{}", schedule.id);

    app.post(format!("{url}/run"))
        .acting_as(&owner)
        .await
        .assert_status(202)
        .assert_json_path("status", "queued")
        .assert_json_path("done", false);
    app.post(format!("{url}/run"))
        .acting_as(&owner)
        .await
        .assert_status(409)
        .assert_json_path("code", "schedule_run_in_progress");
    app.get(&url)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("status", "queued");
    app.get(&url).acting_as(&other).await.assert_not_found();

    queue.assert_pushed_times::<RunSchedule>(1);

    Ok(())
}

#[laravel::test]
async fn a_schedule_without_a_server_never_runs(app: Application) -> laravel::Result<()> {
    let owner = user("nowhere@example.com").await?;
    let mut schedule = create!(Schedule {
        user_id: owner.id,
        name: "panel-shell",
        cron_expression: "0 0 * * *",
        command: "echo on-the-panel",
    })
    .await?;

    app.post(format!("/api/v1/schedules/{}/run", schedule.id))
        .acting_as(&owner)
        .await
        .assert_status(422)
        .assert_json_path("code", "schedule_server_missing");

    // Even a job that was queued anyway must not execute on the panel host...
    update!(schedule {
        last_status: Some(ScheduleStatus::Queued),
        run_id: Some("current"),
    })
    .await?;
    let job = |run_id: &str| RunSchedule {
        schedule_id: schedule.id,
        run_id: run_id.to_string(),
    };
    app.job(job("superseded")).await.assert_succeeded();
    let untouched = Schedule::find_or_fail(schedule.id).await?;
    assert_eq!(untouched.last_status, Some(ScheduleStatus::Queued));

    app.job(job("current")).await.assert_succeeded();
    let ran = Schedule::find_or_fail(schedule.id).await?;
    assert_eq!(ran.last_status, Some(ScheduleStatus::Failed));
    assert!(!ran.last_output.unwrap_or_default().contains("on-the-panel"));
    Ok(())
}

async fn panel_host(owner: &User) -> laravel::Result<Server> {
    app::actions::schedules::panel_server(owner).await
}

async fn service_on_server(owner: &User) -> laravel::Result<Service> {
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
    create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "worker",
    })
    .await
}

#[laravel::test]
async fn a_schedule_remembers_the_container_it_targets(app: Application) -> laravel::Result<()> {
    let owner = user("target@example.com").await?;
    let service = service_on_server(&owner).await?;

    app.post(format!("/services/{}/schedules", service.id))
        .acting_as(&owner)
        .json(serde_json::json!({
            "name": "inside",
            "cron_expression": "0 0 * * *",
            "command": "true",
            "service_name": "web",
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    let schedule = Schedule::query()
        .filter(Schedule::user_id.eq(owner.id))
        .first()
        .await?
        .expect("schedule should be created");
    assert_eq!(schedule.service_name.as_deref(), Some("web"));
    let url = format!("/services/{}/schedules/{}", service.id, schedule.id);
    let body = |container: &str| {
        serde_json::json!({
            "name": "inside",
            "cron_expression": "0 0 * * *",
            "command": "true",
            "service_name": container,
        })
    };

    app.patch(&url)
        .acting_as(&owner)
        .json(body("web;reboot"))
        .await
        .assert_invalid(&["service_name"]);
    assert_eq!(
        Schedule::find_or_fail(schedule.id).await?.service_name.as_deref(),
        Some("web")
    );

    app.patch(&url)
        .acting_as(&owner)
        .json(body(""))
        .await
        .assert_status(302);
    assert_eq!(Schedule::find_or_fail(schedule.id).await?.service_name, None);

    Ok(())
}

#[laravel::test]
async fn a_schedule_is_edited_from_its_service_page(app: Application) -> laravel::Result<()> {
    let owner = user("edit@example.com").await?;
    let service = service_on_server(&owner).await?;
    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(service.id),
        name: "nightly",
        cron_expression: "0 0 * * *",
        command: "true",
    })
    .await?;

    app.patch(format!("/services/{}/schedules/{}", service.id, schedule.id))
        .acting_as(&owner)
        .json(serde_json::json!({
            "name": "nightly",
            "cron_expression": "0 4 * * *",
            "command": "false",
            "service_name": "web",
            "enabled": false,
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let saved = Schedule::find_or_fail(schedule.id).await?;
    assert_eq!(saved.cron_expression, "0 4 * * *");
    assert_eq!(saved.service_name.as_deref(), Some("web"));
    assert!(!saved.enabled);

    Ok(())
}

#[derive(Debug, Default)]
struct Docker {
    running: bool,
    commands: Mutex<Vec<String>>,
}

#[async_trait]
impl AgentTransport for Docker {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!("{} {}", request.program, request.args.join(" "));
        if self.running && !line.contains(" exec ") {
            let _ = output
                .send(ExecStreamEvent::Stdout(
                    br#"{"ID":"abc123","Names":"7-web-1","State":"running"}"#.to_vec(),
                ))
                .await;
        }
        self.commands.lock().unwrap().push(line);
        Ok(0)
    }
}

async fn exec_in_web(running: bool, shell: ScheduleShell) -> laravel::Result<(bool, Vec<String>)> {
    let owner = user("exec@example.com").await?;
    let mut service = service_on_server(&owner).await?;
    update!(service {
        kind: ServiceKind::Compose
    })
    .await?;
    let docker = Arc::new(Docker {
        running,
        ..Default::default()
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(docker.clone()));
    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(service.id),
        name: "inspire",
        cron_expression: "0 0 * * *",
        command: "php artisan inspire",
        service_name: Some("web"),
        shell_type: shell,
    })
    .await?;
    let result = run_in_container(&executor, &service, "web", &schedule, "run1").await;
    let commands = docker.commands.lock().unwrap().clone();

    Ok((result.status == ScheduleStatus::Succeeded, commands))
}

#[laravel::test]
async fn a_targeted_command_runs_inside_the_compose_container(_app: Application) -> laravel::Result<()> {
    let (succeeded, commands) = exec_in_web(true, ScheduleShell::Sh).await?;

    assert!(succeeded);
    assert!(commands[0].contains("label=com.docker.compose.service=web"));
    assert_eq!(
        commands[1],
        "docker container exec abc123 sh -c sh -c \"$1\"; exit $? openoxide-run-run1 php artisan inspire"
    );

    Ok(())
}

#[laravel::test]
async fn a_bash_schedule_hands_its_command_to_bash(_app: Application) -> laravel::Result<()> {
    let (succeeded, commands) = exec_in_web(true, ScheduleShell::Bash).await?;

    assert!(succeeded);
    assert_eq!(
        commands[1],
        "docker container exec abc123 sh -c bash -c \"$1\"; exit $? openoxide-run-run1 php artisan inspire"
    );

    Ok(())
}

#[laravel::test]
async fn a_service_schedule_stores_its_shell(app: Application) -> laravel::Result<()> {
    let owner = user("shell@example.com").await?;
    let service = service_on_server(&owner).await?;
    let mut form = serde_json::json!({
        "name": "inspire",
        "cron_expression": "0 0 * * *",
        "command": "php artisan inspire",
        "service_name": "web",
    });
    let stored = || Schedule::query().filter(Schedule::name.eq("inspire")).first_or_fail();

    app.post(format!("/services/{}/schedules", service.id))
        .acting_as(&owner)
        .json(form.clone())
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    let schedule = stored().await?;
    assert_eq!(schedule.shell_type, ScheduleShell::Sh);
    let url = format!("/services/{}/schedules/{}", service.id, schedule.id);

    form["shell_type"] = "bash".into();
    app.patch(&url).acting_as(&owner).json(form.clone()).await;
    assert_eq!(stored().await?.shell_type, ScheduleShell::Bash);

    // Left out, the shell is kept.
    form.as_object_mut().expect("object").remove("shell_type");
    app.patch(&url).acting_as(&owner).json(form.clone()).await;
    assert_eq!(stored().await?.shell_type, ScheduleShell::Bash);

    form["shell_type"] = "zsh".into();
    app.patch(&url).acting_as(&owner).json(form).await;
    assert_eq!(stored().await?.shell_type, ScheduleShell::Bash);

    Ok(())
}

#[laravel::test]
async fn a_missing_container_fails_without_running_anything(_app: Application) -> laravel::Result<()> {
    let (succeeded, commands) = exec_in_web(false, ScheduleShell::Sh).await?;

    assert!(!succeeded);
    assert_eq!(commands.len(), 1);

    Ok(())
}

#[test]
fn the_schedules_page_only_calls_routes_that_exist() {
    let page = include_str!("../resources/js/components/shared/ScriptSchedules.tsx");

    assert!(!page.contains("/toggle"));
    assert_eq!(page.matches("/enabled`").count(), 1);
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Schedule User",
        email: email,
        password: "password123",
    })
    .await
}

#[laravel::test]
async fn every_run_is_kept_and_an_active_one_can_be_cancelled(app: Application) -> laravel::Result<()> {
    let owner = user("history@example.com").await?;
    let service = service_on_server(&owner).await?;
    let schedule = create!(Schedule {
        user_id: owner.id,
        service_id: Some(service.id),
        name: "slow",
        cron_expression: "0 0 * * *",
        command: "sleep 60",
    })
    .await?;
    let runs = format!("/schedules/{}/runs", schedule.id);
    let cancel = format!("/schedules/{}/cancellations", schedule.id);

    // The first run fails on a server without an SSH key, the second stays queued.
    app.post(format!("/schedules/{}/run", schedule.id))
        .acting_as(&owner)
        .await;
    let _queue = queue::fake();
    app.post(format!("/schedules/{}/run", schedule.id))
        .acting_as(&owner)
        .await;

    app.post(&cancel).acting_as(&owner).await.assert_status(302);

    app.get(&runs)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_count_at("results", 2)
        .assert_json_path("results.0.status", "cancelled")
        .assert_json_path("results.1.status", "failed");
    assert_eq!(
        Schedule::find_or_fail(schedule.id).await?.last_status,
        Some(ScheduleStatus::Cancelled)
    );
    app.post(&cancel)
        .header("accept", "application/json")
        .acting_as(&owner)
        .await
        .assert_status(409)
        .assert_json_path("code", "schedule_not_running");

    Ok(())
}

#[laravel::test]
async fn a_schedule_keeps_its_time_zone_and_description_and_refuses_unreadable_ones(
    app: Application,
) -> laravel::Result<()> {
    let user = user("zones@example.com").await?;
    let schedule = |cron: &str, timezone: &str| {
        serde_json::json!({
            "name": "zoned",
            "cron_expression": cron,
            "timezone": timezone,
            "description": "Prunes images",
            "script": "true",
        })
    };

    for (body, field) in [
        (schedule("0 25 * * *", "UTC"), "cron_expression"),
        (schedule("0 2 * * *", "Mars/Olympus"), "timezone"),
    ] {
        app.post("/schedules")
            .acting_as(&user)
            .json(body)
            .await
            .assert_invalid(&[field]);
    }

    app.post("/schedules")
        .acting_as(&user)
        .json(schedule("0 2 * * *", "Asia/Kolkata"))
        .await
        .assert_redirect_to("/schedules");

    let saved = Schedule::query()
        .filter(Schedule::user_id.eq(user.id))
        .first()
        .await?
        .expect("schedule should be created");
    assert_eq!(saved.timezone.as_deref(), Some("Asia/Kolkata"));
    assert_eq!(saved.description.as_deref(), Some("Prunes images"));

    Ok(())
}
