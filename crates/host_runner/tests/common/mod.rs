#![allow(dead_code)]
use agent_grpc::{AgentServiceClient, AgentServiceServer};
use host_runner::capabilities::exec::Policy;
use host_runner::modules::ModuleStore;
use host_runner::sandbox::{Sandbox, SandboxConfig};
use host_runner::service::{HostConfig, HostService};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio_stream::StreamExt;
use tonic::transport::Channel;

const PRELUDE: &str = r#"
 (import "oxide" "respond" (func $respond (param i32 i32)))
 (import "oxide" "exec" (func $exec (param i32 i32) (result i32)))
 (import "oxide" "result_read" (func $result_read (param i32 i32) (result i32)))
 (memory (export "memory") 1)
 (global $bump (mut i32) (i32.const 1024))
 (func (export "alloc") (param $n i32) (result i32) (local $p i32)
   (local.set $p (global.get $bump))
   (global.set $bump (i32.add (local.get $p) (local.get $n)))
   (local.get $p))
"#;

/// Guest that answers every op with `text`.
pub fn echo_guest(text: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {PRELUDE} (data (i32.const 0) "{text}")
        (func (export "handle") (param i32 i32 i32 i32) (result i32)
          (call $respond (i32.const 0) (i32.const {})) (i32.const 0)))"#,
        text.len()
    ))
    .unwrap()
}

/// Grows memory one page at a time until the host stops it.
pub fn oom_guest() -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {PRELUDE}
        (func (export "handle") (param i32 i32 i32 i32) (result i32)
          (loop $l
            (if (i32.eq (memory.grow (i32.const 1)) (i32.const -1)) (then (return (i32.const 1))))
            (br $l))
          (i32.const 0)))"#
    ))
    .unwrap()
}

pub fn spin_guest() -> Vec<u8> {
    wat::parse_str(format!(r#"(module {PRELUDE} (func (export "handle") (param i32 i32 i32 i32) (result i32) (loop $l (br $l)) (i32.const 0)))"#)).unwrap()
}

/// Forwards `args_json` to the `exec` capability and responds with the JSON (or error text).
pub fn exec_guest() -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {PRELUDE}
        (func (export "handle") (param $op i32) (param $ol i32) (param $ap i32) (param $al i32) (result i32)
          (local $n i32) (local $m i32)
          (local.set $n (call $exec (local.get $ap) (local.get $al)))
          (local.set $m (call $result_read (i32.const 4096) (i32.const 8192)))
          (call $respond (i32.const 4096) (local.get $m))
          (select (i32.const 0) (i32.const 1) (i32.ge_s (local.get $n) (i32.const 0)))))"#
    ))
    .unwrap()
}

/// Calls the `oxide.<import>` primitive with `args_json`, responds with its payload; exit 0 on
/// success, 1 when the host returned an error message.
pub fn primitive_guest(import: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "oxide" "{import}" (func $prim (param i32 i32) (result i32)))
        (import "oxide" "respond" (func $respond (param i32 i32)))
        (import "oxide" "result_read" (func $result_read (param i32 i32) (result i32)))
        (memory (export "memory") 2)
        (func (export "alloc") (param $n i32) (result i32) (i32.const 1024))
        (func (export "handle") (param $op i32) (param $ol i32) (param $ap i32) (param $al i32) (result i32)
          (local $n i32) (local $m i32)
          (local.set $n (call $prim (local.get $ap) (local.get $al)))
          (local.set $m (call $result_read (i32.const 8192) (i32.const 65536)))
          (call $respond (i32.const 8192) (local.get $m))
          (select (i32.const 0) (i32.const 1) (i32.ge_s (local.get $n) (i32.const 0)))))"#
    ))
    .unwrap()
}

/// Emits `chunks` x 64 KiB through `emit_chunk` (50 MiB at 800).
pub fn flood_guest(chunks: u32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "oxide" "emit_chunk" (func $emit (param i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (func (export "alloc") (param i32) (result i32) (i32.const 0))
        (func (export "handle") (param i32 i32 i32 i32) (result i32) (local $i i32)
          (loop $l
            (drop (call $emit (i32.const 1) (i32.const 0) (i32.const 65536)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br_if $l (i32.lt_u (local.get $i) (i32.const {chunks}))))
          (i32.const 0)))"#
    ))
    .unwrap()
}

/// One huge `memory.grow` (6 GiB worth of pages) which the StoreLimits must refuse.
pub fn greedy_guest(pages: u32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {PRELUDE}
        (func (export "handle") (param i32 i32 i32 i32) (result i32)
          (i32.eqz
            (i32.and
              (i32.eq (memory.grow (i32.const {pages})) (i32.const -1))
              (i32.eq (memory.size) (i32.const 1))))))"#
    ))
    .unwrap()
}

pub fn sandbox(max_mem: u64, tee_root: &Path) -> Arc<Sandbox> {
    sandbox_with(max_mem, tee_root, |_| {})
}

pub fn sandbox_with(max_mem: u64, tee_root: &Path, tweak: impl FnOnce(&mut SandboxConfig)) -> Arc<Sandbox> {
    let mut config = SandboxConfig {
        default_mem: 4 << 20,
        max_mem,
        policy: Policy {
            tee_prefixes: vec![tee_root.to_path_buf()],
            fs_roots: vec![tee_root.to_path_buf()],
            ..Default::default()
        },
        ..Default::default()
    };
    tweak(&mut config);
    Sandbox::new(config).unwrap()
}

/// Resident set size of this process in bytes.
pub fn rss_bytes() -> u64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = statm.split_whitespace().nth(1).unwrap().parse().unwrap();
    pages * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64
}

pub struct TestHost {
    pub dir: tempfile::TempDir,
    pub sandbox: Arc<Sandbox>,
    pub store: Arc<ModuleStore>,
    pub client: AgentServiceClient<Channel>,
    pub root: PathBuf,
}

pub async fn start_host(allow_shell: bool) -> TestHost {
    start_host_with(allow_shell, |_| {}).await
}

pub async fn start_host_with(allow_shell: bool, tweak: impl FnOnce(&mut SandboxConfig)) -> TestHost {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    let sandbox = sandbox_with(64 << 20, &root, tweak);
    let store = ModuleStore::open(dir.path().join("modules"), sandbox.clone()).unwrap();
    let config = HostConfig {
        allow_shell,
        upload_roots: vec![root.clone()],
        instance_id: "test-instance".into(),
        ..Default::default()
    };
    let svc = HostService::new(store.clone(), sandbox.clone(), config);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(AgentServiceServer::new(svc))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener).map(|socket| {
                let socket = socket?;
                socket.set_nodelay(true)?;
                Ok::<_, std::io::Error>(socket)
            })),
    );
    let client = AgentServiceClient::connect(format!("http://{addr}")).await.unwrap();
    TestHost {
        dir,
        sandbox,
        store,
        client,
        root,
    }
}
