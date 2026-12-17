//! Compose files for the Swarm stacks the panel itself owns: its Traefik and the panel with its
//! database. Everything goes through the YAML serializer, so no value is ever spliced into text.

use serde_json::{Map, Value, json};

use crate::services::agent::types::{
    SWARM_INTERNAL_NETWORK, SWARM_NETWORK, TRAEFIK_CONTAINER_DIR, TRAEFIK_HOST_DIR, TRAEFIK_IMAGE,
};

pub const STACKS_DIR: &str = "/opt/openoxide/stacks";
pub const TRAEFIK_STACK: &str = "openoxide-traefik";
/// The Swarm service of [`TRAEFIK_STACK`]: `{stack}_{service}`.
pub const TRAEFIK_SERVICE: &str = "openoxide-traefik_traefik";
pub const PANEL_STACK: &str = "openoxide-panel";
pub const PANEL_SERVICE: &str = "openoxide-panel_panel";
pub const PANEL_MIGRATE_SERVICE: &str = "openoxide-panel_panel-migrate";
pub const PANEL_DB_SERVICE: &str = "openoxide-panel_postgres";
pub const POSTGRES_IMAGE: &str = "postgres:16";
/// Node label that pins the panel database to a chosen node; managers are used without it.
pub const DB_NODE_LABEL: &str = "openoxide.role";
pub const EDGE_NODE_LABEL: &str = "openoxide.edge";

pub fn stack_file(stack: &str) -> String {
    format!("{STACKS_DIR}/{stack}/stack.yml")
}

fn yaml(value: Value) -> String {
    serde_yaml_ng::to_string(&value).expect("a JSON value is always valid YAML")
}

fn external(name: &str) -> Value {
    json!({ "external": true, "name": name })
}

/// Traefik as one replica on a manager, bound to 80/443 in `host` mode so it sees client addresses.
/// `host` ports cannot overlap during an update, so the update stops the old task first.
pub fn render_traefik_stack(edge_labelled: bool) -> String {
    let mut constraints = vec!["node.role == manager".to_string()];
    if edge_labelled {
        constraints.push(format!("node.labels.{EDGE_NODE_LABEL} == true"));
    }
    yaml(json!({
        "version": "3.8",
        "services": { "traefik": {
            "image": TRAEFIK_IMAGE,
            "ports": [
                { "target": 80, "published": 80, "protocol": "tcp", "mode": "host" },
                { "target": 443, "published": 443, "protocol": "tcp", "mode": "host" },
                { "target": 443, "published": 443, "protocol": "udp", "mode": "host" },
            ],
            "volumes": [
                { "type": "bind", "source": "/var/run/docker.sock", "target": "/var/run/docker.sock" },
                { "type": "bind", "source": TRAEFIK_HOST_DIR, "target": TRAEFIK_CONTAINER_DIR },
            ],
            "networks": [SWARM_NETWORK],
            "deploy": {
                "mode": "replicated",
                "replicas": 1,
                "placement": { "constraints": constraints },
                "update_config": { "parallelism": 1, "order": "stop-first" },
                "restart_policy": { "condition": "any" },
            },
        } },
        "networks": { SWARM_NETWORK: external(SWARM_NETWORK) },
    }))
}

/// Fails unless the published ports are exactly the ones Traefik needs, each in `host` mode. Swarm
/// has accepted the service while binding nothing on hosts where the ports were taken.
pub fn assert_host_ports(ports: &[Value]) -> Result<(), String> {
    for (protocol, port) in [("tcp", 80), ("tcp", 443), ("udp", 443)] {
        let published = ports.iter().find(|entry| {
            entry["Protocol"] == protocol && entry["PublishedPort"] == port && entry["TargetPort"] == port
        });
        match published.map(|entry| entry["PublishMode"].as_str().unwrap_or_default()) {
            Some("host") => {}
            Some(mode) => {
                return Err(format!(
                    "Traefik publishes {port}/{protocol} in `{mode}` mode, not `host`."
                ));
            }
            None => return Err(format!("Traefik does not publish {port}/{protocol}.")),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelDatabase {
    /// `postgres:16` on the internal overlay: the panel can update start-first.
    Postgres,
    /// A file on the panel's volume: one writer, so updates stop the old task first.
    Sqlite,
}

pub struct PanelStack<'a> {
    pub image: &'a str,
    pub database: PanelDatabase,
    /// The domain Traefik's Swarm provider routes to the panel; none leaves it on its published ports.
    pub domain: Option<&'a str>,
    pub https: bool,
    /// Pin Postgres to nodes labelled [`DB_NODE_LABEL`]`=panel-db` instead of any manager.
    pub database_node_label: bool,
}

impl PanelStack<'_> {
    fn start_first(&self) -> bool {
        self.database == PanelDatabase::Postgres
    }

    fn environment(&self) -> Value {
        let mut env = Map::new();
        let mut set = |key: &str, value: &str| {
            env.insert(key.to_string(), json!(value));
        };
        set("APP_NAME", "${APP_NAME:-OpenOxide}");
        set("APP_ENV", "production");
        set("APP_DEBUG", "false");
        set("OPENOXIDE_SWARM", "true");
        set("APP_KEY_FILE", "/run/secrets/openoxide_app_key");
        set("APP_URL", "${APP_URL:-http://localhost:${PORT:-8000}}");
        set("SESSION_DRIVER", "database");
        set("CACHE_STORE", "database");
        set("QUEUE_CONNECTION", "database");
        set("BROADCAST_CONNECTION", "reverb");
        set("REVERB_APP_ID", "${REVERB_APP_ID:-openoxide}");
        set("REVERB_APP_KEY", "${REVERB_APP_KEY:-openoxide-key}");
        set("REVERB_APP_SECRET_FILE", "/run/secrets/openoxide_reverb_secret");
        set("REVERB_HOST", "${REVERB_HOST:-localhost}");
        set("REVERB_PORT", "${REVERB_PORT:-8080}");
        set("REVERB_SCHEME", "http");
        set("REVERB_SERVER_HOST", "127.0.0.1");
        set("REVERB_SERVER_PORT", "8080");
        set("REVERB_INTERNAL_URL", "http://127.0.0.1:8080");
        set("OPENOXIDE_PUBLIC_URL", "${OPENOXIDE_PUBLIC_URL:-}");
        set("OPENOXIDE_PUBLIC_IP", "${OPENOXIDE_PUBLIC_IP:-}");
        set("OPENOXIDE_TUNNEL_LISTEN", "0.0.0.0:7443");
        set("OPENOXIDE_TUNNEL_PORT", "${TUNNEL_PORT:-7443}");
        set("OPENOXIDE_TUNNEL_PUBLIC", "${OPENOXIDE_TUNNEL_PUBLIC:-}");
        set("OPENOXIDE_CURRENT_HOST", "${OPENOXIDE_CURRENT_HOST:-}");
        set("OPENOXIDE_CURRENT_HOST_PORT", "${OPENOXIDE_CURRENT_HOST_PORT:-22}");
        set("OPENOXIDE_CURRENT_HOST_USER", "${OPENOXIDE_CURRENT_HOST_USER:-root}");
        set(
            "OPENOXIDE_CURRENT_HOST_OWNER_ID",
            "${OPENOXIDE_CURRENT_HOST_OWNER_ID:-}",
        );
        set("OPENOXIDE_CURRENT_HOST_KEY", "${OPENOXIDE_CURRENT_HOST_KEY:-}");
        set("OPENOXIDE_UPDATE_PUBLIC_KEY", "${OPENOXIDE_UPDATE_PUBLIC_KEY:-}");
        match self.database {
            PanelDatabase::Postgres => {
                set("DB_CONNECTION", "postgres");
                set("DB_HOST", "postgres");
                set("DB_DATABASE", "openoxide");
                set("DB_USERNAME", "openoxide");
                set("DB_PASSWORD_FILE", "/run/secrets/openoxide_pg_password");
            }
            PanelDatabase::Sqlite => {
                set("DB_CONNECTION", "sqlite");
                set("DATABASE_URL", "sqlite:///app/storage/database.sqlite");
            }
        }
        Value::Object(env)
    }

    fn secrets(&self) -> Vec<&'static str> {
        let mut secrets = vec!["openoxide_app_key", "openoxide_reverb_secret"];
        if self.database == PanelDatabase::Postgres {
            secrets.push("openoxide_pg_password");
        }
        secrets
    }

    fn networks(&self) -> Vec<&'static str> {
        match self.database {
            PanelDatabase::Postgres => vec![SWARM_INTERNAL_NETWORK, SWARM_NETWORK],
            PanelDatabase::Sqlite => vec![SWARM_NETWORK],
        }
    }

    fn labels(&self) -> Value {
        let Some(domain) = self.domain.filter(|domain| !domain.is_empty()) else {
            return json!({});
        };
        let router = "openoxide-panel";
        let mut labels = Map::new();
        let mut set = |key: String, value: String| {
            labels.insert(key, json!(value));
        };
        set("traefik.enable".into(), "true".into());
        set("traefik.swarm.network".into(), SWARM_NETWORK.into());
        set(
            format!("traefik.http.routers.{router}.rule"),
            format!("Host(`{domain}`)"),
        );
        set(
            format!("traefik.http.routers.{router}.entrypoints"),
            if self.https { "websecure" } else { "web" }.into(),
        );
        set(
            format!("traefik.http.services.{router}.loadbalancer.server.port"),
            "8000".into(),
        );
        if self.https {
            set(
                format!("traefik.http.routers.{router}.tls.certresolver"),
                "letsencrypt".into(),
            );
        }
        Value::Object(labels)
    }

    /// Ports a database-less install is reached on. Behind Traefik the routing mesh is enough, and
    /// `ingress` ports let a start-first update overlap the old and new task; `host` ports cannot.
    fn ports(&self) -> Value {
        let mode = if self.start_first() { "ingress" } else { "host" };
        json!([
            { "target": 8000, "published": "${PORT:-8000}", "protocol": "tcp", "mode": mode },
            { "target": 7443, "published": "${TUNNEL_PORT:-7443}", "protocol": "tcp", "mode": mode },
        ])
    }

    fn panel_service(&self) -> Value {
        let order = if self.start_first() {
            "start-first"
        } else {
            "stop-first"
        };
        json!({
            "image": self.image,
            "init": true,
            "environment": self.environment(),
            "secrets": self.secrets(),
            "networks": self.networks(),
            "ports": self.ports(),
            "volumes": [
                "storage:/app/storage",
                "${OPENOXIDE_LOCAL_SSH_DIR:-./local-ssh}:/run/openoxide/local-ssh:ro",
            ],
            "healthcheck": {
                "test": ["CMD", "curl", "-fsS", "http://127.0.0.1:8000/up"],
                "interval": "10s", "timeout": "5s", "retries": 6, "start_period": "60s",
            },
            "deploy": {
                "mode": "replicated",
                "replicas": 1,
                "labels": self.labels(),
                "placement": { "constraints": ["node.role == manager"] },
                "update_config": {
                    "parallelism": 1, "order": order, "failure_action": "rollback", "monitor": "30s",
                },
                "rollback_config": { "parallelism": 1, "order": order },
                "restart_policy": { "condition": "any" },
            },
        })
    }

    /// Runs the migrations once, before the panel service is updated, so two panel tasks that overlap
    /// during a start-first update never migrate concurrently.
    fn migrate_service(&self) -> Value {
        let mut migrate = self.panel_service();
        migrate["command"] = json!(["migrate", "--force"]);
        migrate["ports"] = Value::Null;
        migrate["healthcheck"] = json!({ "disable": true });
        migrate["deploy"] = json!({
            "mode": "replicated-job",
            "replicas": 1,
            "placement": { "constraints": ["node.role == manager"] },
            "restart_policy": { "condition": "none" },
        });
        migrate
            .as_object_mut()
            .map(|map| map.retain(|_, value| !value.is_null()));
        migrate
    }

    fn postgres_service(&self) -> Value {
        let constraint = if self.database_node_label {
            format!("node.labels.{DB_NODE_LABEL} == panel-db")
        } else {
            "node.role == manager".to_string()
        };
        json!({
            "image": POSTGRES_IMAGE,
            "environment": {
                "POSTGRES_USER": "openoxide",
                "POSTGRES_DB": "openoxide",
                "POSTGRES_PASSWORD_FILE": "/run/secrets/openoxide_pg_password",
            },
            "secrets": ["openoxide_pg_password"],
            "volumes": ["openoxide-pgdata:/var/lib/postgresql/data"],
            "networks": [SWARM_INTERNAL_NETWORK],
            "healthcheck": {
                "test": ["CMD-SHELL", "pg_isready -U openoxide -d openoxide"],
                "interval": "10s", "timeout": "5s", "retries": 6,
            },
            "stop_grace_period": "60s",
            "deploy": {
                "mode": "replicated",
                "replicas": 1,
                "placement": { "constraints": [constraint] },
                "update_config": { "parallelism": 1, "order": "stop-first" },
                "restart_policy": { "condition": "any" },
            },
        })
    }

    pub fn render(&self) -> String {
        let mut services = Map::new();
        if self.database == PanelDatabase::Postgres {
            services.insert("postgres".into(), self.postgres_service());
        }
        services.insert("panel-migrate".into(), self.migrate_service());
        services.insert("panel".into(), self.panel_service());

        let mut networks = Map::new();
        networks.insert(SWARM_NETWORK.into(), external(SWARM_NETWORK));
        let mut volumes = Map::new();
        volumes.insert("storage".into(), json!({ "name": "openoxide-storage" }));
        if self.database == PanelDatabase::Postgres {
            networks.insert(SWARM_INTERNAL_NETWORK.into(), external(SWARM_INTERNAL_NETWORK));
            volumes.insert("openoxide-pgdata".into(), json!({}));
        }
        let secrets: Map<String, Value> = self
            .secrets()
            .into_iter()
            .map(|name| (name.to_string(), external(name)))
            .collect();

        yaml(json!({
            "version": "3.8",
            "services": services,
            "networks": networks,
            "volumes": volumes,
            "secrets": secrets,
        }))
    }
}
