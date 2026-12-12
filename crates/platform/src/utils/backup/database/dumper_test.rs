use super::*;
use os::exec::LocalExecutor;

fn executor() -> CommandExecutor {
    CommandExecutor::Local(LocalExecutor::new())
}

fn pg(user: &str, password: &str, db: &str) -> DatabaseDumper {
    DatabaseDumper::Postgres {
        creds: DbCredentials {
            user: user.into(),
            password: password.into(),
            database: db.into(),
        },
        target: ContainerTarget {
            service_name: "svc".into(),
        },
    }
}

fn mysql(user: &str, password: &str, db: &str) -> DatabaseDumper {
    DatabaseDumper::Mysql {
        creds: DbCredentials {
            user: user.into(),
            password: password.into(),
            database: db.into(),
        },
        target: ContainerTarget {
            service_name: "svc".into(),
        },
    }
}

#[test]
fn single_quote_in_credential_cannot_break_out() {
    // Gate G3: a `'` in a username must be escaped as '\'', not terminate
    // the surrounding single-quoted token inside the container shell.
    let dump = pg("o'brien", "ignored", "orders").inner_dump_command(&executor());
    assert!(
        dump.contains("'-U' 'o'\\''brien'"),
        "username not safely quoted, got: {dump}"
    );
    // The injected fragment must not survive as bare shell syntax.
    assert!(!dump.contains("o'brien '--no-password'"));
}

#[test]
fn normal_credentials_are_wrapped_intact() {
    let dump = pg("app", "p@ss w0rd", "mydb").inner_dump_command(&executor());
    assert!(dump.contains("'-U' 'app'"));
    assert!(dump.contains("'mydb' | gzip"));
}

#[test]
fn mysql_password_never_appears_in_dump_argv() {
    let dump = mysql("app", "s3cr3t", "orders").inner_dump_command(&executor());
    assert!(!dump.contains("s3cr3t"), "password leaked into script: {dump}");
    assert_eq!(
        mysql("app", "s3cr3t", "orders").secret_env(),
        Some(("MYSQL_PWD", "s3cr3t".into()))
    );
}

#[test]
fn pipefail_is_set_for_dump_chains() {
    let dump = pg("app", "x", "db").inner_dump_command(&executor());
    assert!(dump.starts_with("set -eo pipefail"));
}

fn creds(user: &str, password: &str, database: &str) -> DbCredentials {
    DbCredentials {
        user: user.into(),
        password: password.into(),
        database: database.into(),
    }
}

fn target() -> ContainerTarget {
    ContainerTarget {
        service_name: "svc".into(),
    }
}

#[test]
fn golden_generated_scripts_for_every_engine() {
    let e = executor();

    let dump = |d: &DatabaseDumper| d.inner_dump_command(&e);
    let restore = |d: &DatabaseDumper| d.inner_restore_command(&e);
    let check = |d: &DatabaseDumper| d.connection_check_command();

    let postgres = pg("app", "pw", "mydb");
    assert_eq!(
        dump(&postgres),
        "set -eo pipefail\npg_dump '-Fc' '--no-acl' '--no-owner' '-h' 'localhost' '-U' 'app' '--no-password' 'mydb' | gzip\n"
    );
    assert_eq!(
        restore(&postgres),
        "set -eo pipefail\ngunzip | pg_restore '-U' 'app' '-d' 'mydb' '-O' '--clean' '--if-exists'\n"
    );
    assert_eq!(
        check(&postgres),
        "set -e\npg_isready '-h' 'localhost' '-U' 'app' '-d' 'mydb'\n"
    );

    let mysql = mysql("app", "pw", "orders");
    assert_eq!(
        dump(&mysql),
        "set -eo pipefail\nmysqldump '--default-character-set=utf8mb4' '-u' 'root' '--single-transaction' '--no-tablespaces' '--routines' '--quick' 'orders' | gzip\n"
    );
    assert_eq!(
        restore(&mysql),
        "set -eo pipefail\ngunzip | mysql '-u' 'root' 'orders'\n"
    );
    assert_eq!(check(&mysql), "set -e\nmysqladmin '-u' 'root' 'ping'\n");

    let mariadb = DatabaseDumper::MariaDb {
        creds: creds("maria", "pw", "shop"),
        target: target(),
    };
    assert_eq!(
        dump(&mariadb),
        "set -eo pipefail\nmariadb-dump '--user=maria' '--single-transaction' '--routines' '--quick' '--databases' 'shop' | gzip\n"
    );
    assert_eq!(
        restore(&mariadb),
        "set -eo pipefail\ngunzip | mariadb '-u' 'maria' 'shop'\n"
    );
    assert_eq!(check(&mariadb), "set -e\nmariadb-admin '--user=maria' 'ping'\n");

    let mongo = DatabaseDumper::Mongo {
        creds: creds("mongo", "pw", "logs"),
        target: target(),
    };
    assert_eq!(
        dump(&mongo),
        "set -eo pipefail\nmongodump '-d' 'logs' '-u' 'mongo' '-p' 'pw' '--archive' '--authenticationDatabase' 'admin' '--gzip'\n"
    );
    assert_eq!(
        restore(&mongo),
        "set -eo pipefail\nmongorestore '--username' 'mongo' '--password' 'pw' '--authenticationDatabase' 'admin' '--db' 'logs' '--archive' '--gzip' '--drop'\n"
    );
    assert_eq!(
        check(&mongo),
        "set -e\nmongosh '--quiet' '-u' 'mongo' '-p' 'pw' '--eval' 'db.runCommand({ping:1}).ok' '--authenticationDatabase' 'admin'\n"
    );

    let libsql = DatabaseDumper::LibSql {
        database: "main".into(),
        target: target(),
    };
    assert_eq!(
        dump(&libsql),
        "set -eo pipefail\ntar '-cf' '-' '-C' '/var/lib/sqld' 'main' | gzip\n"
    );
    assert_eq!(
        restore(&libsql),
        "set -eo pipefail\ngunzip | tar '-xf' '-' '-C' '/var/lib/sqld'\n"
    );
    assert_eq!(check(&libsql), "set -e\ntest '-d' '/var/lib/sqld'\n");

    let redis = DatabaseDumper::Redis {
        target: target(),
        password: None,
    };
    assert_eq!(
        dump(&redis),
        "set -eo pipefail\nredis-cli 'BGSAVE'\nsleep '1'\ncat '/data/dump.rdb' | gzip\n"
    );
    assert_eq!(restore(&redis), "set -eo pipefail\ngunzip > '/data/dump.rdb'\n");
    assert_eq!(check(&redis), "set -e\nredis-cli 'PING'\n");
}

#[test]
fn containers_are_found_by_swarm_label_name_or_openoxide_labels() {
    let dumper = DatabaseDumper::Postgres {
        creds: DbCredentials {
            user: "u".into(),
            password: "p".into(),
            database: "d".into(),
        },
        target: ContainerTarget {
            service_name: "openoxide-svc-12".into(),
        },
    };
    let filters: Vec<String> = dumper.container_filters().iter().map(ToString::to_string).collect();
    assert_eq!(
        filters,
        [
            "label=com.docker.swarm.service.name=openoxide-svc-12",
            "name=^openoxide-svc-12$",
            "label=io.openoxide.service=openoxide-svc-12",
            "label=openoxide.service_id=12",
        ]
    );
    assert_eq!(pg("u", "p", "d").container_filters().len(), 3);
}

#[test]
fn a_redis_password_travels_in_the_environment() {
    let redis = DatabaseDumper::Redis {
        target: target(),
        password: Some("s3cret".into()),
    };
    assert_eq!(redis.secret_env(), Some(("REDISCLI_AUTH", "s3cret".into())));
    assert!(!redis.inner_dump_command(&executor()).contains("s3cret"));
}
