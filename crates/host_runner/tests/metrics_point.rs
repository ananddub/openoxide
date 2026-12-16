use host_runner::metrics::Counters;

fn counters(total: u64, idle: u64, load1: f64) -> Counters {
    Counters::parse(&format!(
        r#"{{"cpu_total":{total},"cpu_idle":{idle},"mem_total_kb":8000000,"mem_available_kb":5000000,"uptime":42,"load1":{load1}}}"#
    ))
    .unwrap()
}

#[test]
fn cpu_is_the_busy_share_between_two_readings() {
    let point = counters(2000, 1500, 0.5).point(Some(&counters(1000, 900, 0.5)));
    assert!((point.cpu - 40.0).abs() < 1e-9, "{}", point.cpu);
}

#[test]
fn the_first_reading_has_no_cpu_and_carries_the_real_load() {
    let point = counters(1000, 900, 1.25).point(None);
    assert_eq!(point.cpu, 0.0);
    assert_eq!(point.load1, 1.25);
    assert!((point.mem_used_gb - 3.072).abs() < 1e-9);
    assert_eq!(point.uptime, 42);
}

#[test]
fn bad_json_is_an_error() {
    assert!(Counters::parse("nope").is_err());
}
