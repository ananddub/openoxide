use app::services::host_usage::metrics_from;
use os::system::usage::MemInfo;

#[test]
fn ssh_samples_share_the_metrics_shape_of_a_host_link() {
    let mem = MemInfo {
        total: 8_000_000_000,
        available: 4_900_000_000,
    };
    let metrics = metrics_from(37.5, &mem, 0.8, 90);
    assert_eq!(metrics.cpu_percent, 37.5);
    assert_eq!((metrics.mem_used, metrics.mem_total), (3_100_000_000, 8_000_000_000));
    assert_eq!((metrics.load1, metrics.uptime_seconds), (0.8, 90));
}
