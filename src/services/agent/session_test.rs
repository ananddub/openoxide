use super::*;

#[test]
fn stats_map_to_services() {
    let stat = |name: &str, project: Option<&str>, cpu: f64, mem: u64| ContainerStat {
        name: name.into(),
        compose_project: project.map(str::to_string),
        cpu_percent: cpu,
        mem_used: mem,
        mem_limit: 100,
    };
    let totals = aggregate_service_stats(&[
        stat("openoxide-svc-4", None, 1.0, 10),
        stat("9-web-1", Some("9"), 2.0, 20),
        stat("9-db-1", Some("9"), 3.0, 30),
        stat("openoxide-traefik", None, 9.0, 99),
        stat("random", Some("my-stack"), 9.0, 99),
    ]);
    assert_eq!(totals.len(), 2);
    assert_eq!(totals[0].service_id, 4);
    assert_eq!(totals[1].service_id, 9);
    assert_eq!(
        (totals[1].cpu_percent, totals[1].mem_used, totals[1].mem_limit),
        (5.0, 50, 200)
    );
}

#[test]
fn output_keeps_the_tail() {
    let big = "a".repeat(MAX_OUTPUT_BYTES);
    let out = append_output(Some(&big), "tail");
    assert_eq!(out.len(), MAX_OUTPUT_BYTES);
    assert!(out.ends_with("tail"));
}
