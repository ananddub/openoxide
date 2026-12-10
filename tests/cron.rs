use app::console::is_due;

#[test]
fn cron_expressions_match_their_minute() {
    // 2026-01-05 (a Monday) 02:00:30 UTC.
    let at = 1_767_578_430;

    assert!(is_due("0 2 * * *", at));
    assert!(is_due("*/5 * * * *", at));
    assert!(is_due("0 2 1 * 1", at));
    assert!(!is_due("1 2 * * *", at));
    assert!(!is_due("0 2 1 * 2", at));
    assert!(!is_due("not a cron", at));
}
