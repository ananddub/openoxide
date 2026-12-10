use super::*;

#[test]
fn backoff_grows_is_jittered_capped_and_resets() {
    let mut b = Backoff::with_seed(Duration::from_secs(1), Duration::from_secs(60), 42);
    let mut prev_mid = 0.0;
    for n in 0..12u32 {
        let d = b.next_delay().as_secs_f64();
        let mid = (2f64.powi(n as i32)).min(60.0);
        assert!(d >= mid * 0.75 - 1e-9 && d <= mid * 1.25 + 1e-9, "attempt {n}: {d}");
        assert!(mid >= prev_mid);
        prev_mid = mid;
    }
    b.reset();
    assert!(b.next_delay() <= Duration::from_millis(1250));
    let a: Vec<_> = (0..5)
        .map(|_| Backoff::with_seed(Duration::from_secs(1), Duration::from_secs(60), 1).next_delay())
        .collect();
    let mut seeded = Backoff::with_seed(Duration::from_secs(1), Duration::from_secs(60), 99);
    let varied: std::collections::HashSet<_> = (0..8).map(|_| seeded.next_delay().subsec_nanos()).collect();
    assert!(varied.len() > 1 && a.windows(2).all(|w| w[0] == w[1]));
}
