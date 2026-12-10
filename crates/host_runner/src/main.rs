use agent_grpc::AgentServiceServer;
use host_runner::capabilities::exec::Policy;
use host_runner::capabilities::toolbox::Toolbox;
use host_runner::modules::ModuleStore;
use host_runner::sandbox::{RunRequest, Sandbox, SandboxConfig};
use host_runner::service::{HostConfig, HostService};
use host_runner::tunnel::{self, TunnelConfig};
use std::sync::Arc;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::{Request, Status};

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
    let mut policy = Policy::default();
    // Extra writable/readable roots for modules, e.g. `/etc/traefik:/srv/apps`.
    for root in env("OPENOXIDE_FS_ROOTS", "").split(':').filter(|r| !r.is_empty()) {
        policy.fs_roots.push(root.into());
        policy.tee_prefixes.push(root.into());
    }
    if let Ok(sock) = std::env::var("OPENOXIDE_DOCKER_SOCKET") {
        policy.unix_sockets.insert(0, sock.into());
    }
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    policy.toolbox = Toolbox::from_settings(&mut args, |key| std::env::var(key).ok())?;
    if let Some(toolbox) = &policy.toolbox {
        tracing::info!(container = %toolbox.container, image = %toolbox.image, "toolbox mode");
    }
    let mut config = SandboxConfig {
        policy,
        ..Default::default()
    };
    if let Some(mb) = std::env::var("OPENOXIDE_MODULE_MEM_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        config.max_mem = mb << 20;
    }
    let sandbox = Sandbox::new(config)?;

    // Dev subcommand: `openoxide-host run-module <file.wasm> <op> [args-json]`.
    if args.first().map(String::as_str) == Some("run-module") {
        let bytes = std::fs::read(args.get(1).ok_or("usage: run-module <file> <op> [json]")?)?;
        let module = sandbox.compile(&bytes)?;
        let req = RunRequest {
            op: args.get(2).cloned().unwrap_or_else(|| "describe".into()),
            args_json: args.get(3).cloned().unwrap_or_default(),
            ..Default::default()
        };
        let out = tokio::task::spawn_blocking(move || sandbox.run(&module, &req)).await?;
        println!(
            "{}",
            if out.ok {
                out.output
            } else {
                format!("error ({:?}): {}", out.trap, out.error)
            }
        );
        return Ok(());
    }

    let store = ModuleStore::open(
        env("OPENOXIDE_MODULES_DIR", "/var/lib/openoxide/modules"),
        sandbox.clone(),
    )?;
    let config = HostConfig {
        allow_shell: env("OPENOXIDE_ALLOW_SHELL", "0") == "1",
        instance_id: std::env::var("OPENOXIDE_INSTANCE_ID").unwrap_or_else(|_| HostConfig::default().instance_id),
        ..Default::default()
    };
    let token = std::env::var("OPENOXIDE_TOKEN").ok().filter(|t| !t.is_empty());
    let instance_id = config.instance_id.clone();
    let svc = Arc::new(HostService::new(store, sandbox, config));
    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(feature = "tls")]
    let mtls = host_runner::tls::tunnel_mtls_from_env(|key| std::env::var(key).ok())?;
    #[cfg(not(feature = "tls"))]
    let mtls = None;

    // Dial-out mode for NAT/private VMs: the panel reaches us through the connection we open.
    let tunnel = std::env::var("OPENOXIDE_TUNNEL_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .map(|addr| {
            let cfg = TunnelConfig {
                panel_addr: addr,
                token: token.clone().unwrap_or_default(),
                instance_id,
                tls: env("OPENOXIDE_TUNNEL_TLS", "0") == "1",
                mtls,
            };
            tunnel::run(cfg, svc.clone(), std::future::pending())
        });

    let listen = env("OPENOXIDE_GRPC_LISTEN", "127.0.0.1:50051");
    let direct = async {
        if listen == "off" {
            return std::future::pending::<Result<(), Box<dyn std::error::Error>>>().await;
        }
        let addr = listen.parse()?;
        tracing::info!(%addr, "openoxide-host listening");
        let mut server = tonic::transport::Server::builder()
            .tcp_nodelay(true)
            .tcp_keepalive(Some(agent_grpc::TCP_KEEPALIVE))
            .http2_keepalive_interval(Some(agent_grpc::KEEPALIVE_INTERVAL))
            .http2_keepalive_timeout(Some(agent_grpc::KEEPALIVE_TIMEOUT));
        #[cfg(feature = "tls")]
        if let Some(tls) = host_runner::tls::direct_tls_from_env(|key| std::env::var(key).ok())? {
            server = server.tls_config(tls)?;
        }
        server
            .add_service(InterceptedService::new(
                AgentServiceServer::from_arc(svc.clone()),
                BearerAuth {
                    token: token.map(Into::into),
                },
            ))
            .serve(addr)
            .await?;
        Ok(())
    };

    tokio::select! {
        r = direct => r?,
        _ = async { match tunnel { Some(t) => t.await, None => std::future::pending().await } } => {}
        _ = shutdown => {}
    }
    Ok(())
}

/// Static bearer check for the direct listener (the tunnel authenticates in its hello line).
#[derive(Clone)]
struct BearerAuth {
    token: Option<Arc<str>>,
}

impl Interceptor for BearerAuth {
    fn call(&mut self, req: Request<()>) -> Result<Request<()>, Status> {
        let Some(token) = &self.token else { return Ok(req) };
        let presented = req
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        if presented.is_some_and(|p| constant_time_eq(p.as_bytes(), token.as_bytes())) {
            Ok(req)
        } else {
            Err(Status::unauthenticated("bad token"))
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
