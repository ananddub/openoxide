use std::ffi::CString;

pub const PROC_ALLOW: [&str; 8] = [
    "/proc/stat",
    "/proc/meminfo",
    "/proc/loadavg",
    "/proc/uptime",
    "/proc/net/dev",
    "/proc/cpuinfo",
    "/proc/version",
    "/proc/diskstats",
];

pub fn read_proc(path: &str) -> Result<String, String> {
    if !PROC_ALLOW.contains(&path) {
        return Err(format!("read_proc: `{path}` is not allow-listed"));
    }
    std::fs::read_to_string(path).map_err(|e| format!("read_proc: {e}"))
}

/// Returns `(used, total)` bytes for the filesystem holding `path`.
pub fn disk_usage(path: &str) -> Result<(u64, u64), String> {
    if !path.starts_with('/') {
        return Err("disk_usage: path must be absolute".into());
    }
    let c = CString::new(path).map_err(|_| "disk_usage: invalid path".to_string())?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return Err(format!("disk_usage: {}", std::io::Error::last_os_error()));
    }
    let frsize = st.f_frsize as u64;
    let total = st.f_blocks as u64 * frsize;
    let free = st.f_bfree as u64 * frsize;
    Ok((total.saturating_sub(free), total))
}
