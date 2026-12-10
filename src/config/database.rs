use laravel::config::app::Environment;
use laravel::config::database::{ConnectionConfig, Database, Source};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel"),
        )
        .apply_env(env);

    if env.get::<Environment>("APP_ENV").is_some_and(|env| env.is_local())
        && let Some(connection) = database.connections.get_mut(&database.default)
        && let Source::Url(url) = &mut connection.source
        && url.starts_with("sqlite:")
    {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        if !path.ends_with(":memory:") && !query.split('&').any(|option| option == "mode=memory") {
            // Laravel applies SQLite URL options in order, so explicit settings take precedence.
            *url = format!("{path}?journal_mode=wal&synchronous=normal&{query}");
        }
    }

    database
}
