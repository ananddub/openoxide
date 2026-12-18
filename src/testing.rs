use std::sync::atomic::{AtomicU64, Ordering};

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    // Every test app has its own database, so its ids repeat; its log files need their own directory too.
    static APPS: AtomicU64 = AtomicU64::new(0);
    let log_dir = std::env::temp_dir().join(format!(
        "openoxide-test-logs-{}-{}",
        std::process::id(),
        APPS.fetch_add(1, Ordering::Relaxed)
    ));
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OPENOXIDE_LOG_DIR", log_dir.to_str().unwrap_or("storage/app/logs")),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
