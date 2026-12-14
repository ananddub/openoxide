use platform::utils::backup::database::Scratch;
use platform::utils::backup::database::{BackupRunner, ContainerTarget, DatabaseDumper, DbCredentials, S3Destination};

use super::engine::Engine;
use super::plan::{container_name, data_dir};
use crate::models::Service;

/// The logical dump of a running database service, plus the directory it is staged in on hosts that
/// cannot pipe: the service's own data mount, which the host and the container both see.
pub struct DatabaseDump {
    pub dumper: DatabaseDumper,
    pub scratch: Scratch,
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
            scratch: Scratch {
                host_dir: data_dir(service.id),
                container_dir: engine.data_path(&image).trim_end_matches('/').to_string(),
            },
        })
    }

    pub fn runner<'a>(
        &'a self,
        executor: &'a os::exec::CommandExecutor,
        destination: &'a S3Destination,
    ) -> BackupRunner<'a> {
        BackupRunner::new(executor, &self.dumper, destination).staged_through(self.scratch.clone())
    }
}
