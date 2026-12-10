use app::models::{AuditLog, Project, Service, User};
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;

fn database_sessions_app() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

#[laravel::test(app = database_sessions_app)]
async fn users_can_list_and_revoke_only_their_other_sessions(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let endpoint = "/settings/sessions";
    let credentials = [
        ("email", user.email.as_str()),
        ("password", "password"),
        ("remember", "true"),
    ];
    let login = app.post("/login").form(credentials).await;
    login.assert_redirect_to("/projects");
    let device = app
        .post("/login")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0) Chrome/131.0 Safari/537.36 Edg/131.0",
        )
        .form(credentials)
        .await;
    device
        .assert_redirect_to("/projects")
        .assert_cookie_present("remember_web");
    let third = app.post("/login").form(credentials).await;
    third.assert_redirect_to("/projects");
    let other_login = app
        .post("/login")
        .form([("email", other.email.as_str()), ("password", "password")])
        .await;
    other_login.assert_redirect_to("/projects");

    app.get(endpoint).await.assert_redirect_to("/login");
    app.delete(endpoint).await.assert_redirect_to("/login");
    let response = app.get(endpoint).with_cookies_from(&login).await;
    response.assert_ok().assert_header("cache-control", "no-store");
    let data = response.json();
    let sessions = data.as_array().unwrap();
    assert_eq!(sessions.len(), 3);
    assert_eq!(sessions.iter().filter(|row| row["is_current"] == true).count(), 1);
    let current = sessions.iter().find(|row| row["is_current"] == true).unwrap();
    let edge = sessions.iter().find(|row| row["browser"] == "Edge").unwrap();
    let device_session = device.cookie(&app.config().session.cookie).unwrap();
    assert_ne!(edge["key"], device_session);
    assert_eq!(edge["os"], "Windows");
    assert_eq!(edge["ip_address"], "127.0.0.1");
    assert!(edge["last_activity"].is_string());
    assert_eq!(edge["is_current"], false);

    let other_sessions: serde_json::Value = app.get(endpoint).with_cookies_from(&other_login).await.json();
    for key in [&current["key"], &other_sessions[0]["key"]] {
        app.delete(format!("{endpoint}/{}", key.as_str().unwrap()))
            .with_cookies_from(&login)
            .await
            .assert_not_found();
    }

    let broadcasts = laravel::broadcast::fake();
    app.delete(format!("{endpoint}/{}", edge["key"].as_str().unwrap()))
        .with_cookies_from(&login)
        .await
        .assert_no_content();
    app.get("/settings")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    app.get("/settings").with_cookies_from(&third).await.assert_ok();

    app.delete(endpoint).with_cookies_from(&login).await.assert_no_content();
    app.get("/settings")
        .with_cookies_from(&third)
        .await
        .assert_redirect_to("/login");
    app.get("/settings").with_cookies_from(&login).await.assert_ok();
    app.get("/settings").with_cookies_from(&other_login).await.assert_ok();
    let events = broadcasts.broadcast_named("dashboard.invalidated");
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event.payload["scope"] == "settings"));

    Ok(())
}

#[laravel::test]
async fn user_can_manage_account_and_view_audit_logs(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Account User",
        email: "account@example.com",
        password: "oldpassword123",
    })
    .await?;

    app.get("/settings").acting_as(&user).await.assert_ok();

    app.patch("/settings/profile")
        .acting_as(&user)
        .header("referer", "/projects")
        .form([("name", "Updated Account"), ("email", "updated-account@example.com")])
        .await
        .assert_redirect_to("/projects");

    let refreshed = User::find(user.id).await?.unwrap();
    assert_eq!(refreshed.name, "Updated Account");
    assert_eq!(refreshed.email, "updated-account@example.com");

    app.patch("/settings/profile")
        .acting_as(&refreshed)
        .header("referer", "/projects")
        .form([("name", "Updated Account"), ("email", "Updated-Account@Example.com")])
        .await
        .assert_redirect_back_without_errors();

    create!(User {
        name: "Other",
        email: "taken@example.com",
        password: "password123",
    })
    .await?;
    app.patch("/settings/profile")
        .acting_as(&refreshed)
        .form([("name", "Updated Account"), ("email", "TAKEN@example.com")])
        .await
        .assert_invalid(&["email"]);

    app.patch("/settings/password")
        .acting_as(&refreshed)
        .form([
            ("current_password", "wrongpassword"),
            ("password", "newpassword456"),
            ("password_confirmation", "newpassword456"),
        ])
        .await
        .assert_invalid(&["current_password"]);

    app.patch("/settings/password")
        .acting_as(&refreshed)
        .header("referer", "/projects")
        .form([
            ("current_password", "oldpassword123"),
            ("password", "newpassword456"),
            ("password_confirmation", "newpassword456"),
        ])
        .await
        .assert_redirect_to("/projects");

    let after_pw = User::find(user.id).await?.unwrap();
    assert!(hash::check("newpassword456", &after_pw.password).await);

    let logs = AuditLog::query().filter(AuditLog::user_id.eq(user.id)).get().await?;
    assert!(logs.iter().any(|l| l.action == "account.profile_updated"));
    assert!(logs.iter().any(|l| l.action == "account.password_changed"));

    let csv_res = app.get("/settings/audit/export").acting_as(&after_pw).await;
    csv_res.assert_ok();
    assert!(csv_res.text().contains("account.profile_updated"));

    Ok(())
}

#[laravel::test(app = database_sessions_app)]
async fn changing_the_password_keeps_the_current_session_logged_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_redirect_to("/projects");

    let change = app
        .patch("/settings/password")
        .with_cookies_from(&login)
        .header("referer", "/settings")
        .form([
            ("current_password", "password"),
            ("password", "newpassword456"),
            ("password_confirmation", "newpassword456"),
        ])
        .await;
    change
        .assert_redirect_to("/settings")
        .assert_valid(&["current_password", "password"]);

    app.get("/settings").with_cookies_from(&change).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn audit_export_quotes_cells_and_neutralizes_formulas(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    create!(AuditLog {
        user_id: user.id,
        user_email: user.email.as_str(),
        category: "access",
        action: "test.export",
        resource_type: "user",
        resource_name: Some("=1+1"),
        metadata: Some("a,\"b\""),
    })
    .await?;

    let response = app.get("/settings/audit/export").acting_as(&user).await;
    response.assert_ok();
    assert!(response.text().contains("'=1+1,\"a,\"\"b\"\"\""));

    Ok(())
}

#[laravel::test]
async fn audit_log_includes_only_the_users_own_audited_services(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Auditor",
        email: "auditor@example.com",
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other",
        email: "other@example.com",
        password: "password123",
    })
    .await?;
    for owner in [&user, &other] {
        let project = create!(Project {
            user_id: owner.id,
            name: "Shop",
            slug: format!("shop-{}", owner.id),
        })
        .await?;
        create!(Service {
            project_id: project.id,
            name: "cache",
        })
        .await?;
    }
    create!(AuditLog {
        user_id: user.id,
        user_email: &user.email,
        action: "service.restarted",
        category: "deployments",
        resource_type: "service",
        resource_name: "cache",
    })
    .await?;

    app.get("/audit-logs")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("auditServices.0.name", "cache")
        .has_count("auditServices", 1);

    Ok(())
}
