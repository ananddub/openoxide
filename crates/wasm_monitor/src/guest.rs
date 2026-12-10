//! Monitor guest module. Core-module ABI (see `host_runner::abi`):
//! exports `memory`, `alloc`, `handle`; imports `oxide.*` host capabilities.
//! Ops: `describe`, `collect` (raw /proc counters as JSON), `containers` (docker stats lines).

#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod guest {
    use serde::Deserialize;
    use std::fmt::Write;
    use wasm_monitor::docker_stats::{self, Container};

    mod sys {
        #[link(wasm_import_module = "oxide")]
        unsafe extern "C" {
            pub fn unix_http(req_ptr: *const u8, req_len: usize) -> i32;
            pub fn read_proc(path_ptr: *const u8, path_len: usize) -> i32;
            pub fn disk_usage(path_ptr: *const u8, path_len: usize) -> i32;
            pub fn result_read(dst: *mut u8, cap: usize) -> i32;
            pub fn respond(ptr: *const u8, len: usize);
        }
    }

    /// Run a capability call returning a length, then fetch its buffered result.
    fn fetch(call: impl FnOnce() -> i32) -> Result<String, String> {
        let len = call();
        let n = len.unsigned_abs() as usize;
        let mut buf = vec![0u8; n];
        if n > 0 {
            unsafe { sys::result_read(buf.as_mut_ptr(), n) };
        }
        let text = String::from_utf8(buf).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        if len < 0 { Err(text) } else { Ok(text) }
    }

    fn proc_file(path: &str) -> Result<String, String> {
        fetch(|| unsafe { sys::read_proc(path.as_ptr(), path.len()) })
    }

    fn first_cpu_line(stat: &str) -> (u64, u64) {
        let (mut total, mut idle) = (0, 0);
        for (index, field) in stat
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(1)
            .enumerate()
        {
            let value = field.parse::<u64>().unwrap_or_default();
            total += value;
            if matches!(index, 3 | 4) {
                idle += value;
            }
        }
        (total, idle)
    }

    fn meminfo(text: &str, key: &str) -> u64 {
        text.lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn net_totals(dev: &str) -> (u64, u64) {
        let (mut rx, mut tx) = (0, 0);
        for line in dev.lines().skip(2) {
            let Some((iface, rest)) = line.split_once(':') else {
                continue;
            };
            if iface.trim() == "lo" {
                continue;
            }
            let mut fields = rest.split_whitespace();
            rx += fields.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            tx += fields.nth(7).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        }
        (rx, tx)
    }

    fn collect() -> Result<String, String> {
        let stat = proc_file("/proc/stat")?;
        let mem = proc_file("/proc/meminfo")?;
        let uptime = proc_file("/proc/uptime")?;
        let net = proc_file("/proc/net/dev")?;
        let load = proc_file("/proc/loadavg")?;
        let (cpu_total, cpu_idle) = first_cpu_line(&stat);
        let (rx, tx) = net_totals(&net);
        let up = uptime
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0) as u64;
        let load1 = load.split_whitespace().next().unwrap_or("0");
        let (disk_used, disk_total) = fetch(|| unsafe { sys::disk_usage("/".as_ptr(), 1) })
            .ok()
            .and_then(|t| {
                t.split_once(',')
                    .map(|(u, t)| (u.parse::<u64>().unwrap_or(0), t.parse::<u64>().unwrap_or(0)))
            })
            .unwrap_or((0, 0));
        let mut out = String::new();
        let _ = write!(
            out,
            "{{\"cpu_total\":{cpu_total},\"cpu_idle\":{cpu_idle},\"mem_total_kb\":{},\"mem_available_kb\":{},\"uptime\":{up},\"net_rx\":{rx},\"net_tx\":{tx},\"disk_used\":{disk_used},\"disk_total\":{disk_total},\"load1\":{load1}}}",
            meminfo(&mem, "MemTotal:"),
            meminfo(&mem, "MemAvailable:"),
        );
        Ok(out)
    }

    #[derive(Deserialize)]
    struct HttpReply {
        status: u16,
        body: String,
        truncated: bool,
    }

    fn docker_get(socket: &str, path: &str) -> Result<HttpReply, String> {
        #[derive(serde::Serialize)]
        struct Request<'a> {
            socket: &'a str,
            path: &'a str,
            timeout_ms: u32,
        }
        let req = serde_json::to_string(&Request {
            socket,
            path,
            timeout_ms: 2500,
        })
        .map_err(|e| e.to_string())?;
        let reply = fetch(|| unsafe { sys::unix_http(req.as_ptr(), req.len()) })?;
        serde_json::from_str(&reply).map_err(|e| format!("invalid Docker HTTP response: {e}"))
    }

    fn containers(args: &[u8]) -> Result<String, String> {
        #[derive(Deserialize)]
        struct Options {
            socket: Option<String>,
        }
        const LIST: &str = "/containers/json";
        let options = if args.is_empty() {
            None
        } else {
            serde_json::from_slice::<Option<Options>>(args).map_err(|e| e.to_string())?
        };
        let (socket, list) = match options.as_ref().and_then(|options| options.socket.as_deref()) {
            Some(socket) => (socket, docker_get(socket, LIST)?),
            None => match docker_get("/var/run/docker.sock", LIST) {
                Ok(reply) => ("/var/run/docker.sock", reply),
                Err(_) => ("/run/docker.sock", docker_get("/run/docker.sock", LIST)?),
            },
        };
        let containers: Vec<Container> = docker_stats::decode(list.status, list.truncated, list.body.as_bytes())?;
        let mut out = String::new();
        for container in containers {
            let stats = docker_get(socket, &container.stats_path()?)?;
            if let Some(line) = container.stats_line(stats.status, stats.truncated, stats.body.as_bytes())? {
                if out.len() + line.len() + 1 > 1024 * 1024 {
                    return Err("Docker stats exceeded the response size limit".into());
                }
                out.push_str(&line);
                out.push('\n');
            }
        }
        Ok(out)
    }

    fn dispatch(op: &str, args: &[u8]) -> Result<String, String> {
        match op {
            "describe" => {
                Ok(r#"{"name":"monitor","version":"0.1.0","ops":["describe","collect","containers"]}"#.into())
            }
            "collect" => collect(),
            "containers" => containers(args),
            other => Err(format!("unknown op `{other}`")),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn alloc(len: usize) -> *mut u8 {
        let mut v = Vec::<u8>::with_capacity(len.max(1));
        let ptr = v.as_mut_ptr();
        std::mem::forget(v);
        ptr
    }

    /// Returns 0 on success; any other value means the response is an error message.
    #[unsafe(no_mangle)]
    #[allow(clippy::not_unsafe_ptr_arg_deref)] // exported ABI entry point: the host guarantees valid guest pointers
    pub extern "C" fn handle(op_ptr: *const u8, op_len: usize, args_ptr: *const u8, args_len: usize) -> i32 {
        let op = unsafe { std::str::from_utf8(std::slice::from_raw_parts(op_ptr, op_len)).unwrap_or("") };
        let args = unsafe { std::slice::from_raw_parts(args_ptr, args_len) };
        let (code, text) = match dispatch(op, args) {
            Ok(t) => (0, t),
            Err(e) => (1, e),
        };
        unsafe { sys::respond(text.as_ptr(), text.len()) };
        code
    }
}
