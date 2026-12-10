use builder::{Build, BuildStrategy};

#[test]
fn static_images_never_contain_the_git_directory() {
    let plan = Build {
        source_dir: "/opt/app".into(),
        image: "app:1".into(),
        strategy: BuildStrategy::Static {
            publish_directory: String::new(),
            spa: false,
        },
        variables: Vec::new(),
        install_command: None,
        build_command: None,
        start_command: None,
    }
    .plan()
    .unwrap();

    assert!(
        plan.files
            .contains(&("/opt/app/Dockerfile.openoxide.dockerignore".into(), "**/.git\n".into()))
    );
}
