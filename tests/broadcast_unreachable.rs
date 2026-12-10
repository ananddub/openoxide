use std::time::{Duration, Instant};

use app::models::User;
use laravel::testing::prelude::*;

fn public_host_unroutable_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "test-app"),
            ("REVERB_APP_KEY", "test-key"),
            ("REVERB_APP_SECRET", "test-secret"),
            ("REVERB_HOST", "10.255.255.1"),
            ("REVERB_INTERNAL_URL", "http://127.0.0.1:1"),
        ])
        .create()
}

#[laravel::test(app = public_host_unroutable_app)]
async fn creating_a_project_does_not_wait_for_an_unroutable_public_reverb_host(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let started = Instant::now();
    app.post("/projects")
        .acting_as(&user)
        .form([("name", "no-stall")])
        .await
        .assert_redirect_to("/projects");

    assert!(
        started.elapsed() < Duration::from_secs(2),
        "took {:?}",
        started.elapsed()
    );
    Ok(())
}
