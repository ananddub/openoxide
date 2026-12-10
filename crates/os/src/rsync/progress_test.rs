use super::*;

#[test]
fn parses_grouped_bytes_and_percent() {
    let p = parse_progress2("344,244  12%    4.10MB/s    0:00:00  (xfr#1, ir-chk=1001/1005)").expect("should parse");
    assert_eq!(p.transferred_bytes, 344244);
    assert_eq!(p.percent, Some(12));
}

#[test]
fn parses_plain_bytes_without_percent() {
    let p = parse_progress2("9983440266 100%  226.52MB/s  0:00:42").expect("should parse");
    assert_eq!(p.transferred_bytes, 9983440266);
    assert_eq!(p.percent, Some(100));
}

#[test]
fn takes_last_sample_in_a_carriage_return_chunk() {
    let chunk = "1000  1%\r5000  5%\r";
    let p = parse_progress2(chunk).expect("should parse");
    assert_eq!(p.transferred_bytes, 5000);
    assert_eq!(p.percent, Some(5));
}

#[test]
fn rejects_non_progress_lines() {
    assert!(parse_progress2("sending incremental file list").is_none());
    assert!(parse_progress2("rsync error: some files vanished").is_none());
    assert!(parse_progress2("").is_none());
    assert!(parse_progress2("   ").is_none());
}
