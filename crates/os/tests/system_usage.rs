use oxos::OsCli;
use oxos::exec::script::IntoCommand;
use oxos::exec::{CommandExecutor, LocalExecutor};
use oxos::system::usage::{CpuTimes, parse_cpu_times, parse_loadavg, parse_meminfo, parse_proc_uptime};

const STAT: &str = "cpu  100 10 50 800 40 0 5 0 0 0\ncpu0 50 5 25 400 20 0 2 0 0 0\nintr 1\n";

#[test]
fn readers_are_typed_cat_calls_of_proc_files() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let system = OsCli::new(&executor);
    assert_eq!(system.system().cpu_times().build_str(), "cat '/proc/stat'");
    assert_eq!(system.system().meminfo().build_str(), "cat '/proc/meminfo'");
    assert_eq!(system.system().loadavg().build_str(), "cat '/proc/loadavg'");
}

#[test]
fn cpu_times_use_the_aggregate_line_and_count_iowait_as_idle() {
    let times = parse_cpu_times(STAT).unwrap();
    assert_eq!(times, CpuTimes { total: 1005, idle: 840 });
}

#[test]
fn cpu_percent_is_the_busy_share_between_readings() {
    let earlier = CpuTimes { total: 1000, idle: 900 };
    let later = CpuTimes {
        total: 2000,
        idle: 1500,
    };
    assert_eq!(later.percent_since(&earlier), Some(40.0));
    assert_eq!(later.percent_since(&later), None);
}

#[test]
fn garbage_is_not_a_cpu_reading() {
    assert_eq!(parse_cpu_times("nothing here"), None);
    assert_eq!(parse_cpu_times("cpu  1 2"), None);
}

#[test]
fn meminfo_reads_total_and_available_in_bytes() {
    let text = "MemTotal:        8000 kB\nMemFree:  100 kB\nMemAvailable:    3000 kB\n";
    let mem = parse_meminfo(text).unwrap();
    assert_eq!(
        (mem.total, mem.available, mem.used()),
        (8_192_000, 3_072_000, 5_120_000)
    );
    assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
}

#[test]
fn loadavg_and_uptime() {
    assert_eq!(parse_loadavg("0.52 0.40 0.31 2/345 6789\n"), Some(0.52));
    assert_eq!(parse_loadavg(""), None);
    assert_eq!(parse_proc_uptime("12345.67 9999.00\n"), Some(12345));
}
