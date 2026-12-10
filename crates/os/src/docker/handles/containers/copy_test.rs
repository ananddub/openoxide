use super::*;

#[test]
fn builds_typed_copy_directions() {
    let docker = DockerCli::new_local();
    let upload = docker
        .container("web")
        .upload("/app/config.toml")
        .from_host("/tmp/config.toml")
        .build_command_args();
    assert_eq!(upload, ["cp", "/tmp/config.toml", "web:/app/config.toml"]);

    let download = docker
        .container("web")
        .download("/app/log.txt")
        .to_host("/tmp/log.txt")
        .build_command_args();
    assert_eq!(download, ["cp", "web:/app/log.txt", "/tmp/log.txt"]);
}
