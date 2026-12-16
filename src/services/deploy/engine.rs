use base64::Engine as _;

use crate::models::Service;

#[derive(Clone, Copy)]
pub(super) enum Engine {
    Postgres,
    MySql,
    MariaDb,
    Mongo,
    Redis,
    LibSql,
}

impl Engine {
    pub(super) fn of(db_kind: Option<&str>, image: Option<&str>) -> Result<Self, String> {
        let kind = db_kind.filter(|kind| !kind.is_empty()).or(image).unwrap_or("postgres");
        let kind = kind.to_ascii_lowercase();
        [
            ("postgres", Self::Postgres),
            ("pgvector", Self::Postgres),
            ("mariadb", Self::MariaDb),
            ("mysql", Self::MySql),
            ("mongo", Self::Mongo),
            ("redis", Self::Redis),
            ("libsql", Self::LibSql),
        ]
        .into_iter()
        .find_map(|(name, engine)| kind.contains(name).then_some(engine))
        .ok_or_else(|| format!("Unsupported database engine: {kind}"))
    }

    pub(super) fn default_image(self) -> &'static str {
        match self {
            Self::Postgres => "postgres:18",
            Self::MySql => "mysql:8",
            Self::MariaDb => "mariadb:11",
            Self::Mongo => "mongo:8",
            Self::Redis => "redis:8",
            Self::LibSql => "ghcr.io/tursodatabase/libsql-server:v0.24.32",
        }
    }

    pub(super) fn port(self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::MySql | Self::MariaDb => 3306,
            Self::Mongo => 27017,
            Self::Redis => 6379,
            Self::LibSql => 8080,
        }
    }

    pub(super) fn data_path(self, image: &str) -> &'static str {
        match self {
            // The official image moved its volume up one level in PostgreSQL 18.
            Self::Postgres if major_version(image).is_none_or(|major| major >= 18) => "/var/lib/postgresql",
            Self::Postgres => "/var/lib/postgresql/data",
            Self::MySql | Self::MariaDb => "/var/lib/mysql",
            Self::Mongo => "/data/db",
            Self::Redis => "/data",
            Self::LibSql => "/var/lib/sqld",
        }
    }

    pub(super) fn env(self, user: Option<&str>, password: Option<&str>, name: Option<&str>) -> Vec<(String, String)> {
        let pair = |key: &str, value: Option<&str>| value.map(|value| (key.to_string(), value.to_string()));
        let pairs = match self {
            Self::Postgres => vec![
                pair("POSTGRES_USER", user),
                pair("POSTGRES_PASSWORD", password),
                pair("POSTGRES_DB", name),
            ],
            Self::MySql | Self::MariaDb => {
                let prefix = if matches!(self, Self::MySql) {
                    "MYSQL"
                } else {
                    "MARIADB"
                };
                // `root` already exists; asking the image to create it again fails the boot.
                let user = user.filter(|user| *user != "root");
                vec![
                    pair(&format!("{prefix}_ROOT_PASSWORD"), password),
                    pair(&format!("{prefix}_USER"), user),
                    pair(&format!("{prefix}_PASSWORD"), user.and(password)),
                    pair(&format!("{prefix}_DATABASE"), name),
                ]
            }
            Self::Mongo => vec![
                pair("MONGO_INITDB_ROOT_USERNAME", password.map(|_| user.unwrap_or("root"))),
                pair("MONGO_INITDB_ROOT_PASSWORD", password),
                pair("MONGO_INITDB_DATABASE", name),
            ],
            Self::Redis | Self::LibSql => Vec::new(),
        };
        pairs.into_iter().flatten().collect()
    }

    /// Variables of which the image needs at least one to initialise an empty data directory.
    pub(super) fn password_variables(self) -> &'static [&'static str] {
        match self {
            Self::Postgres => &[
                "POSTGRES_PASSWORD",
                "POSTGRES_PASSWORD_FILE",
                "POSTGRES_HOST_AUTH_METHOD",
            ],
            Self::MySql => &[
                "MYSQL_ROOT_PASSWORD",
                "MYSQL_ROOT_PASSWORD_FILE",
                "MYSQL_ALLOW_EMPTY_PASSWORD",
                "MYSQL_RANDOM_ROOT_PASSWORD",
            ],
            Self::MariaDb => &[
                "MARIADB_ROOT_PASSWORD",
                "MARIADB_ROOT_PASSWORD_FILE",
                "MARIADB_ROOT_PASSWORD_HASH",
                "MARIADB_ALLOW_EMPTY_ROOT_PASSWORD",
                "MARIADB_RANDOM_ROOT_PASSWORD",
                "MYSQL_ROOT_PASSWORD",
                "MYSQL_ALLOW_EMPTY_PASSWORD",
            ],
            Self::Mongo | Self::Redis | Self::LibSql => &[],
        }
    }

    /// A custom Redis command must not silently drop the password the service was given.
    pub(super) fn keep_auth(self, mut command: Vec<String>, password: Option<&str>) -> Vec<String> {
        let has_flag = command.iter().any(|word| word.starts_with("--requirepass"));
        if let (Self::Redis, Some(password), false) = (self, password, has_flag) {
            command.extend(["--requirepass".to_string(), password.to_string()]);
        }
        command
    }

    pub(super) fn command(self, password: Option<&str>) -> Vec<String> {
        if !matches!(self, Self::Redis) {
            return Vec::new();
        }
        let mut command: Vec<String> = ["redis-server", "--appendonly", "yes"].map(String::from).into();
        if let Some(password) = password {
            command.extend(["--requirepass".to_string(), password.to_string()]);
        }
        command
    }
}

fn major_version(image: &str) -> Option<u32> {
    let (_, tag) = image.rsplit('/').next()?.split_once(':')?;
    let digits: String = tag
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

pub const SQLD_NODES: [&str; 3] = ["standalone", "primary", "replica"];

/// The field and message to reject, so a replica is never left without a primary to follow.
pub fn sqld_error(node: &str, primary_url: Option<&str>) -> Option<(&'static str, String)> {
    let primary_url = primary_url.map(str::trim).filter(|url| !url.is_empty());
    if !SQLD_NODES.contains(&node) {
        return Some(("sqld_node", "Node must be primary, replica or standalone.".to_string()));
    }
    match (node == "replica", primary_url) {
        (true, None) => Some((
            "sqld_primary_url",
            "A replica needs the primary URL it follows.".to_string(),
        )),
        (false, Some(_)) => Some(("sqld_primary_url", "Only a replica follows a primary URL.".to_string())),
        _ => None,
    }
}

/// How `sqld` is started: the node role, its primary and the ports it listens on.
pub(super) struct Sqld<'a> {
    node: &'a str,
    primary_url: Option<&'a str>,
    namespaces: bool,
}

impl<'a> Sqld<'a> {
    pub(super) const GRPC_PORT: u16 = 5001;
    pub(super) const ADMIN_PORT: u16 = 5000;

    pub(super) fn of(service: &'a Service) -> Result<Self, String> {
        let primary_url = service
            .sqld_primary_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty());
        if let Some((_, error)) = sqld_error(&service.sqld_node, primary_url) {
            return Err(error);
        }
        Ok(Self {
            node: &service.sqld_node,
            primary_url,
            namespaces: service.enable_namespaces,
        })
    }

    pub(super) fn env(&self, user: Option<&str>, password: Option<&str>) -> Vec<(String, String)> {
        let mut env = vec![("SQLD_NODE".to_string(), self.node.to_string())];
        if let Some(url) = self.primary_url {
            env.push(("SQLD_PRIMARY_URL".to_string(), url.to_string()));
        }
        if let Some(password) = password {
            let credentials = format!("{}:{password}", user.unwrap_or("admin"));
            env.push((
                "SQLD_HTTP_AUTH".to_string(),
                format!(
                    "basic:{}",
                    base64::engine::general_purpose::STANDARD.encode(credentials)
                ),
            ));
        }
        env
    }

    /// Run through a shell, as the image's entrypoint is replaced with `/bin/sh -c`.
    pub(super) fn command(&self, custom: Option<&str>, arguments: Option<&str>) -> Vec<String> {
        let mut line = custom.map(str::to_string).unwrap_or_else(|| {
            format!(
                "sqld --db-path iku.db --http-listen-addr 0.0.0.0:8080 --grpc-listen-addr 0.0.0.0:{} --admin-listen-addr 0.0.0.0:{}",
                Self::GRPC_PORT,
                Self::ADMIN_PORT
            )
        });
        if self.namespaces && !line.contains("--enable-namespaces") {
            line.push_str(" --enable-namespaces");
        }
        if let Some(arguments) = arguments {
            line.push(' ');
            line.push_str(arguments);
        }
        vec!["-c".to_string(), line]
    }
}
