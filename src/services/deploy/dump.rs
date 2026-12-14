use platform::utils::backup::database::Scratch;
use platform::utils::backup::database::{BackupRunner, ContainerTarget, DatabaseDumper, DbCredentials, S3Destination};

use super::engine::Engine;
use super::plan::{container_name, data_dir};
use crate::models::Service;

/// The logical dump of a running database, plus the directory it is staged in on hosts that cannot
/// pipe: a database service's own data mount, which the host and the container both see.
pub struct DatabaseDump {
    pub dumper: DatabaseDumper,
    pub scratch: Option<Scratch>,
    /// The compose project and service of a database inside a stack started with `docker compose`.
    pub compose: Option<(String, String)>,
}

impl DatabaseDump {
    pub fn of(service: &Service) -> Result<Self, String> {
        let engine = Engine::of(service.db_kind.as_deref(), service.image.as_deref())?;
        let image = service
            .image
            .clone()
            .unwrap_or_else(|| engine.default_image().to_string());
        let password = service
            .db_password_encrypted
            .as_ref()
            .map(|password| password.to_string())
            .filter(|password| !password.is_empty())
            .unwrap_or_default();
        let name = service.db_name.clone().filter(|name| !name.is_empty());
        let user = service.db_user.clone().filter(|user| !user.is_empty());
        let target = ContainerTarget {
            service_name: container_name(service.id),
        };
        let creds = |default_user: &str, default_database: Option<&str>| {
            let user = user.clone().unwrap_or_else(|| default_user.to_string());
            let database = name.clone().or(default_database.map(str::to_string));
            database.map(|database| DbCredentials {
                user,
                password: password.clone(),
                database,
            })
        };
        let missing = || "The database service has no database name to back up.".to_string();
        let user_or = user.clone().unwrap_or_else(|| "postgres".to_string());
        let dumper = match engine {
            Engine::Postgres => DatabaseDumper::Postgres {
                creds: creds("postgres", Some(&user_or)).ok_or_else(missing)?,
                target,
            },
            Engine::MySql => DatabaseDumper::Mysql {
                creds: creds("root", None).ok_or_else(missing)?,
                target,
            },
            Engine::MariaDb => DatabaseDumper::MariaDb {
                creds: creds("root", None).ok_or_else(missing)?,
                target,
            },
            Engine::Mongo => DatabaseDumper::Mongo {
                creds: creds("root", Some("admin")).ok_or_else(missing)?,
                target,
            },
            Engine::Redis => DatabaseDumper::Redis {
                target,
                password: (!password.is_empty()).then_some(password.clone()),
            },
            Engine::LibSql => DatabaseDumper::LibSql {
                database: name.clone().unwrap_or_else(|| "data.sqld".to_string()),
                target,
            },
        };

        Ok(Self {
            dumper,
            scratch: Some(Scratch {
                host_dir: data_dir(service.id),
                container_dir: engine.data_path(&image).trim_end_matches('/').to_string(),
            }),
            compose: None,
        })
    }

    /// A database running as `compose_service` of a compose stack. The panel knows nothing about it,
    /// so the engine, database and credentials are the ones the backup rule was given.
    pub fn compose(
        service: &Service,
        compose_service: &str,
        db_type: &str,
        database: Option<&str>,
        user: Option<&str>,
        password: &str,
    ) -> Result<Self, String> {
        let stack = service
            .compose_type
            .as_deref()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("stack"));
        // Stack tasks carry the swarm service label; compose containers are found by project and service.
        let target = ContainerTarget {
            service_name: format!("{}_{compose_service}", service.id),
        };
        let database = database.filter(|name| !name.is_empty()).map(str::to_string);
        let user = user.filter(|user| !user.is_empty());
        let creds = |default_user: &str, default_database: Option<&str>| {
            let user = user.unwrap_or(default_user).to_string();
            let database = database.clone().or(default_database.map(str::to_string));
            database
                .map(|database| DbCredentials {
                    user,
                    password: password.to_string(),
                    database,
                })
                .ok_or_else(|| "Enter the name of the database to back up.".to_string())
        };
        let dumper = match db_type {
            "postgres" => DatabaseDumper::Postgres {
                creds: creds("postgres", Some(user.unwrap_or("postgres")))?,
                target,
            },
            "mysql" => DatabaseDumper::Mysql {
                creds: creds("root", None)?,
                target,
            },
            "mariadb" => DatabaseDumper::MariaDb {
                creds: creds("root", None)?,
                target,
            },
            "mongo" => DatabaseDumper::Mongo {
                creds: creds("root", Some("admin"))?,
                target,
            },
            other => return Err(format!("Unsupported database engine: {other}")),
        };

        Ok(Self {
            dumper,
            scratch: None,
            compose: (!stack).then(|| (service.id.to_string(), compose_service.to_string())),
        })
    }

    /// Dumps and restores `name` instead. Redis and libSQL have no database to choose.
    pub fn with_database(mut self, name: Option<&str>) -> Self {
        if let (Some(name), Some(creds)) = (name.filter(|name| !name.is_empty()), self.credentials_mut()) {
            creds.database = name.to_string();
        }
        self
    }

    pub fn database(&self) -> Option<&str> {
        match &self.dumper {
            DatabaseDumper::Postgres { creds, .. }
            | DatabaseDumper::Mysql { creds, .. }
            | DatabaseDumper::MariaDb { creds, .. }
            | DatabaseDumper::Mongo { creds, .. } => Some(&creds.database),
            DatabaseDumper::Redis { .. } | DatabaseDumper::LibSql { .. } => None,
        }
    }

    /// MariaDB dumps name their database, and Mongo archives are filtered by it, so neither can be
    /// loaded into a database other than the one it came from.
    pub fn restores_only_into_source(&self) -> bool {
        matches!(
            self.dumper,
            DatabaseDumper::MariaDb { .. } | DatabaseDumper::Mongo { .. }
        )
    }

    fn credentials_mut(&mut self) -> Option<&mut DbCredentials> {
        match &mut self.dumper {
            DatabaseDumper::Postgres { creds, .. }
            | DatabaseDumper::Mysql { creds, .. }
            | DatabaseDumper::MariaDb { creds, .. }
            | DatabaseDumper::Mongo { creds, .. } => Some(creds),
            DatabaseDumper::Redis { .. } | DatabaseDumper::LibSql { .. } => None,
        }
    }

    pub fn runner<'a>(
        &'a self,
        executor: &'a os::exec::CommandExecutor,
        destination: &'a S3Destination,
    ) -> BackupRunner<'a> {
        let mut runner = BackupRunner::new(executor, &self.dumper, destination);
        if let Some(scratch) = &self.scratch {
            runner = runner.staged_through(scratch.clone());
        }
        if let Some((project, service)) = &self.compose {
            runner = runner.in_compose(project, service);
        }
        runner
    }
}
