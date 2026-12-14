use os::archive::tar::TarCompression;
use os::archive::{GunzipBuilder, GzipBuilder};
use os::database::{
    MariadbAdminBuilder, MariadbClientBuilder, MariadbDumpBuilder, MongodumpBuilder, MongorestoreBuilder,
    MongoshBuilder, MysqlAdminBuilder, MysqlClientBuilder, MysqldumpBuilder, PgDumpBuilder, PgIsReadyBuilder,
    PgRestoreBuilder, RedisCliBuilder,
};
use os::docker::query::filter::ContainerFilter;
use os::exec::CommandExecutor;
use os::{
    OsCli,
    exec::script::{ScriptPipeline, sh},
};

#[derive(Debug, Clone)]
pub struct DbCredentials {
    pub user: String,
    pub password: String,
    pub database: String,
}

#[derive(Debug, Clone)]
pub struct ContainerTarget {
    pub service_name: String,
}

#[derive(Debug, Clone)]
pub enum DatabaseDumper {
    Postgres {
        creds: DbCredentials,
        target: ContainerTarget,
    },
    Mysql {
        creds: DbCredentials,
        target: ContainerTarget,
    },
    MariaDb {
        creds: DbCredentials,
        target: ContainerTarget,
    },
    Mongo {
        creds: DbCredentials,
        target: ContainerTarget,
    },
    LibSql {
        database: String,
        target: ContainerTarget,
    },
    Redis {
        target: ContainerTarget,
        password: Option<String>,
    },
}

impl DatabaseDumper {
    /// The in-container dump command as a compiled shell script. Each stage is
    /// a typed `os` builder (fully shell-quoted, Gate G3) written inline in
    /// `sh!`, so the code reads exactly like the shell it emits.
    pub fn inner_dump_command(&self, executor: &CommandExecutor) -> String {
        let script = match self {
            Self::Postgres { creds: c, .. } => sh!(
                pipe![
                    PgDumpBuilder::new()
                        .format_custom()
                        .no_acl()
                        .no_owner()
                        .host("localhost")
                        .username(&c.user)
                        .no_password()
                        .database(&c.database),
                    GzipBuilder::new()
                ];
            ),
            Self::Mysql { creds: c, .. } => sh!(
                // Password is delivered via MYSQL_PWD (see `secret_env`), not argv.
                pipe![
                    MysqldumpBuilder::new()
                        .default_character_set("utf8mb4")
                        .username("root")
                        .single_transaction()
                        .no_tablespaces()
                        .routines()
                        .quick()
                        .database(&c.database),
                    GzipBuilder::new()
                ];
            ),
            Self::MariaDb { creds: c, .. } => sh!(
                pipe![
                    MariadbDumpBuilder::new()
                        .username(&c.user)
                        .single_transaction()
                        .routines()
                        .quick()
                        .databases(&c.database),
                    GzipBuilder::new()
                ];
            ),
            Self::Mongo { creds: c, .. } => sh!(
                MongodumpBuilder::new()
                    .database(&c.database)
                    .username(&c.user)
                    .password(&c.password)
                    .archive()
                    .authentication_database("admin")
                    .gzip();
            ),
            Self::LibSql { database, .. } => sh!(
                pipe![
                    OsCli::new(executor)
                        .archive("/dev/null")
                        .tar()
                        .compression(TarCompression::None)
                        .create()
                        .to_stdout()
                        .entry_from("/var/lib/sqld", database),
                    GzipBuilder::new()
                ];
            ),
            Self::Redis { .. } => sh!(
                RedisCliBuilder::new().bgsave();
                sleep(1);
                pipe![cmd("cat", "/data/dump.rdb"), GzipBuilder::new()];
            ),
        };
        ScriptPipeline::new().pipefail(true).cmd(script).compile()
    }

    /// The in-container restore command as a compiled shell script (reads the
    /// backup stream on stdin).
    pub fn inner_restore_command(&self, executor: &CommandExecutor) -> String {
        let script = match self {
            Self::Postgres { creds: c, .. } => sh!(
                pipe![
                    GunzipBuilder::new(),
                    PgRestoreBuilder::new()
                        .username(&c.user)
                        .database(&c.database)
                        .no_owner()
                        .clean()
                        .if_exists()
                ];
            ),
            Self::Mysql { creds: c, .. } => sh!(
                pipe![
                    GunzipBuilder::new(),
                    MysqlClientBuilder::new().username("root").database(&c.database)
                ];
            ),
            Self::MariaDb { creds: c, .. } => sh!(
                pipe![
                    GunzipBuilder::new(),
                    MariadbClientBuilder::new().username(&c.user).database(&c.database)
                ];
            ),
            Self::Mongo { creds: c, .. } => sh!(
                MongorestoreBuilder::new()
                    .username(&c.user)
                    .password(&c.password)
                    .authentication_database("admin")
                    .database(&c.database)
                    .archive()
                    .gzip()
                    .drop();
            ),
            Self::LibSql { .. } => sh!(
                pipe![
                    GunzipBuilder::new(),
                    OsCli::new(executor)
                        .archive("/dev/null")
                        .tar()
                        .compression(TarCompression::None)
                        .extract_to("/var/lib/sqld")
                        .from_stdin()
                ];
            ),
            Self::Redis { .. } => sh!(
                cmd("gunzip").stdout(os::exec::script::dsl::OutputTarget::file("/data/dump.rdb"));
            ),
        };
        ScriptPipeline::new().pipefail(true).cmd(script).compile()
    }

    /// Env var that carries the database password into the container so it
    /// never appears in process argv. `None` means the client command embeds
    /// its own auth or needs none.
    pub fn secret_env(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Postgres { creds: c, .. } if !c.password.is_empty() => Some(("PGPASSWORD", c.password.clone())),
            Self::Mysql { creds: c, .. } | Self::MariaDb { creds: c, .. } => Some(("MYSQL_PWD", c.password.clone())),
            Self::Redis {
                password: Some(password),
                ..
            } => Some(("REDISCLI_AUTH", password.clone())),
            _ => None,
        }
    }

    pub fn service_name(&self) -> &str {
        match self {
            Self::Postgres { target, .. }
            | Self::Mysql { target, .. }
            | Self::MariaDb { target, .. }
            | Self::Mongo { target, .. }
            | Self::LibSql { target, .. }
            | Self::Redis { target, .. } => &target.service_name,
        }
    }

    pub fn file_extension(&self) -> &'static str {
        match self {
            Self::Postgres { .. } => "dump.gz",
            Self::Mysql { .. } | Self::MariaDb { .. } => "sql.gz",
            Self::Mongo { .. } => "archive.gz",
            Self::LibSql { .. } => "tar.gz",
            Self::Redis { .. } => "rdb.gz",
        }
    }

    pub fn container_label(&self) -> &'static str {
        "com.docker.swarm.service.name"
    }

    /// Ways to find the service's container, most specific first: the swarm service label, the exact
    /// container name, then the labels OpenOxide puts on containers it creates.
    pub fn container_filters(&self) -> Vec<ContainerFilter> {
        let name = self.service_name();
        let mut filters = vec![
            ContainerFilter::Label(self.container_label().into(), name.into()),
            ContainerFilter::Name(format!("^{name}$")),
            ContainerFilter::Label("io.openoxide.service".into(), name.into()),
        ];
        if let Some(id) = name
            .strip_prefix("openoxide-svc-")
            .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
        {
            filters.push(ContainerFilter::Label("openoxide.service_id".into(), id.into()));
        }
        filters
    }

    pub fn connection_check_command(&self) -> String {
        let script = match self {
            Self::Postgres { creds: c, .. } => sh!(
                PgIsReadyBuilder::new()
                    .host("localhost")
                    .username(&c.user)
                    .database(&c.database);
            ),
            Self::Mysql { .. } => sh!(
                MysqlAdminBuilder::new().username("root").ping();
            ),
            Self::MariaDb { creds: c, .. } => sh!(
                MariadbAdminBuilder::new().username(&c.user).ping();
            ),
            Self::Mongo { creds: c, .. } => sh!(
                MongoshBuilder::new()
                    .quiet()
                    .username(&c.user)
                    .password(&c.password)
                    .eval_script("db.runCommand({ping:1}).ok")
                    .authentication_database("admin");
            ),
            Self::LibSql { .. } => sh!(cmd("test", "-d", "/var/lib/sqld");),
            Self::Redis { .. } => sh!(RedisCliBuilder::new().ping();),
        };
        ScriptPipeline::new().cmd(script).compile()
    }
}

#[cfg(test)]
#[path = "dumper_test.rs"]
mod tests;
