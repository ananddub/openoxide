use super::*;

#[test]
fn test_rclone_sftp_upload() {
    let src = RcloneTarget::Local {
        path: "/tmp/source.txt".to_string(),
    };
    let dest = RcloneTarget::Sftp {
        host: "100.117.217.5".to_string(),
        port: Some(22),
        user: "das".to_string(),
        pass: None,
        key_file: Some("/home/das/.ssh/id_ed25519".to_string()),
        key_use_agent: false,
        path: "/home/das/dest.txt".to_string(),
    };

    let builder = RcloneBuilder::new(RcloneCommand::Copyto)
        .source(src)
        .destination(dest)
        .transfers(4)
        .connect_timeout("10s")
        .ignore_errors();

    let cmd_str = builder.to_command_string();

    // Check that the generated environment variables are present
    assert!(cmd_str.contains("RCLONE_CONFIG_DEST_SFTP_TYPE='sftp'"));
    assert!(cmd_str.contains("RCLONE_CONFIG_DEST_SFTP_HOST='100.117.217.5'"));
    assert!(cmd_str.contains("RCLONE_CONFIG_DEST_SFTP_USER='das'"));
    assert!(cmd_str.contains("RCLONE_CONFIG_DEST_SFTP_PORT='22'"));
    assert!(cmd_str.contains("RCLONE_CONFIG_DEST_SFTP_KEY_FILE='/home/das/.ssh/id_ed25519'"));

    // Check that rclone flags and targets are correct (every token quoted)
    assert!(cmd_str.contains("rclone 'copyto'"));
    assert!(cmd_str.contains("'--transfers=4'"));
    assert!(cmd_str.contains("'--contimeout=10s'"));
    assert!(cmd_str.contains("'--ignore-errors'"));
    assert!(cmd_str.contains("'/tmp/source.txt' 'dest_sftp:/home/das/dest.txt'"));
}

#[test]
fn path_metacharacters_are_contained_by_single_quotes() {
    // Gate G2: a malicious source path must not be able to break out of its
    // token once the string reaches `sh -c`.
    let src = RcloneTarget::Local {
        path: "/tmp/$(touch /tmp/pwned); x".to_string(),
    };
    let dest = RcloneTarget::Local {
        path: "/tmp/dest with space.txt".to_string(),
    };
    let cmd_str = RcloneBuilder::new(RcloneCommand::Copyto)
        .source(src)
        .destination(dest)
        .to_command_string();

    // The `$()`, `;` and space are all inside single quotes, so the shell
    // sees them as literal characters within one argument, not as syntax.
    assert!(
        cmd_str.contains("'/tmp/$(touch /tmp/pwned); x'"),
        "metacharacters must be wrapped in single quotes, got: {cmd_str}"
    );
    assert!(cmd_str.contains("'/tmp/dest with space.txt'"));
}

#[test]
fn checksum_flag_emitted_for_verify_gate() {
    // Gate G4: `rclone check --checksum` needs the flag in argv.
    let cmd_str = RcloneBuilder::new(RcloneCommand::Check)
        .checksum()
        .source(RcloneTarget::Local {
            path: "/tmp/a".to_string(),
        })
        .destination(RcloneTarget::Local {
            path: "b_remote:/tmp/a".to_string(),
        })
        .to_command_string();
    assert!(cmd_str.contains("rclone 'check'"));
    assert!(cmd_str.contains("'--checksum'"));
}
