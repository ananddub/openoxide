use super::desired_replicas;

#[test]
fn reads_the_desired_count_from_service_listings() {
    assert_eq!(desired_replicas("1/1"), Some(1));
    assert_eq!(desired_replicas("0/3"), Some(3));
    assert_eq!(desired_replicas("2/2 (max 1 per node)"), Some(2));
    assert_eq!(desired_replicas(""), None);
}
