use super::strip_project_name;

#[test]
fn only_the_top_level_project_name_is_dropped() {
    let config = [
        "name: my-stack",
        "services:",
        "  db:",
        "    image: postgres",
        "networks:",
        "  default:",
        "    name: my-stack_default",
    ]
    .join("\n");
    let rendered = strip_project_name(&config);
    assert!(!rendered.starts_with("name:"));
    assert!(rendered.contains("services:"));
    assert!(rendered.contains("    name: my-stack_default"));
}
