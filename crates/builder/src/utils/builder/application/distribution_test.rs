use super::distribution_image;

#[test]
fn keeps_an_already_qualified_image() {
    assert_eq!(
        distribution_image("registry.test/api:latest", "registry.test/"),
        "registry.test/api:latest"
    );
}

#[test]
fn qualifies_a_local_image() {
    assert_eq!(
        distribution_image("api:latest", "registry.test"),
        "registry.test/api:latest"
    );
}
