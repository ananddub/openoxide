use app::console::{is_due, is_due_in};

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

#[test]
fn cron_expressions_are_read_in_their_time_zone() {
    // 2026-01-05 02:00:30 UTC is 07:30:30 in India.
    let at = 1_767_578_430;

    assert!(is_due_in("30 7 * * *", "Asia/Kolkata", at));
    assert!(!is_due_in("0 2 * * *", "Asia/Kolkata", at));
}
