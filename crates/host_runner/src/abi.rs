//! Guest ABI (core module, `wasm32-unknown-unknown`, no WASI).
//!
//! Guest exports: `memory`, `alloc(len) -> ptr`, `handle(op_ptr, op_len, args_ptr, args_len) -> i32`
//! (0 = ok, otherwise the response is an error message).
//!
//! Host imports (module `oxide`). Calls returning a length buffer their payload on the host;
//! a negative value means error with message length `-n`; the guest drains it with `result_read`.
//!   exec(req_ptr, req_len) -> i32          JSON {program,args,stdin?,cwd?,timeout_ms?,stream?} -> JSON {exit,stdout,stderr}
//!                                          (`stream: true` inside Invoke forwards output live as chunks)
//!   fs_read(req_ptr, req_len) -> i32       JSON {path} -> file bytes (<= 1 MiB), confined to the host's fs roots
//!   fs_write(req_ptr, req_len) -> i32      JSON {path,content,mode?} -> bytes written; atomic temp + rename
//!   fs_list(req_ptr, req_len) -> i32       JSON {path} -> JSON [{name,kind,size}]
//!   unix_http(req_ptr, req_len) -> i32     JSON {socket|host,method?,path,headers?,body?,timeout_ms?}
//!                                          -> JSON {status,headers,body,truncated}; `socket` must be allow-listed
//!                                          (/var/run/docker.sock), `host` must be loopback
//!   unix_http_stream(req_ptr, req_len)     same request, body streamed as Data chunks; Invoke only
//!   emit_chunk(kind, ptr, len) -> i32      stream bytes to the Invoke caller (1 data, 2 stdout, 3 stderr);
//!                                          blocks on a slow consumer, aborts the guest if the caller left
//!   read_proc(path_ptr, path_len) -> i32   allow-listed /proc files
//!   disk_usage(path_ptr, path_len) -> i32  "used,total" bytes
//!   result_read(dst_ptr, cap) -> i32       copy buffered payload, returns bytes copied
//!   respond(ptr, len)                      set the invocation's output
//!   emit_event(name_ptr, name_len, json_ptr, json_len)
//!   log(level, ptr, len)
pub const IMPORT_MODULE: &str = "oxide";
pub const REQUIRED_EXPORTS: [&str; 3] = ["memory", "alloc", "handle"];
