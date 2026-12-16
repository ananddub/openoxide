use laravel::config::app::Environment;
use laravel::config::database::{ConnectionConfig, Database, Source};
use laravel::config::{self, Env};

const SQLITE_MAX_CONNECTIONS: u32 = 4;

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel"),
        )
        .apply_env(env);

    // A small pool and page cache keep a single-file SQLite database from holding idle connections' memory.
    let unset_pool = env.get::<u32>("DB_MAX_CONNECTIONS").is_none();
    if let Some(connection) = database.connections.get_mut(&database.default)
        && matches!(&connection.source, Source::Url(url) if url.starts_with("sqlite:"))
    {
        if unset_pool {
            connection.max_connections = SQLITE_MAX_CONNECTIONS;
        }
        *connection = connection
            .clone()
            .initialize("PRAGMA cache_size = -2000")
            .initialize("PRAGMA mmap_size = 0");
    }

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
